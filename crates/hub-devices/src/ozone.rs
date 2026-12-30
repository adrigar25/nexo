//! Teclado Ozone Battle Royale (0C45:8006): solo luces. Ver docs/protocolos/ozone-battle-royale.md.
//!
//! Cada cambio reescribe la tabla de luces entera, y puede que el teclado la guarde en su memoria
//! flash. Por eso los cambios seguidos (arrastrar un color) se juntan: ver `set_lighting`.

use crate::apps::OZONE;
use crate::conflict::{blocking_app, ProcessList, SystemProcesses};
use crate::transport::{open_hid, HidInfo, HidTransport};
use hub_core::{Device, DeviceError, DeviceId, DeviceStatus, Effect, Lighting, OfficialApp, Rgb, Sensor, Setting, SettingOptions, SettingValue};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const PAGE: usize = 64;
/// Página más el identificador de informe (0), que hidapi exige delante.
const REPORT_LEN: usize = PAGE + 1;
type Page = [u8; PAGE];

const OP_SESSION: u8 = 0xAB;
const OP_CHECK: u8 = 0x02;
const OP_LIGHTING: u8 = 0x13;
const OP_FINISH: u8 = 0xF0;

const TABLE_PAGES: usize = 18;
const KEYS_OFFSET: usize = 0x200;
const KEYS: usize = 144;
const ACTIVE_OFFSET: usize = 0x440;
const RECORD: usize = 16;

const FX_STATIC: u8 = 0x01;
const FX_COLORS: u8 = 0x06;
const FX_BREATHING: u8 = 0x07;
const FX_SPECTRUM: u8 = 0x08;
const FX_VERTICAL_WAVE: u8 = 0x0A;
const FX_LAST: u8 = 0x13;
const FX_CUSTOM: u8 = 0x80;
const LEVEL_MAX: u8 = 16;
const SPEED: u8 = 12;

const ACK_TRIES: usize = 50;
const ACK_WAIT: Duration = Duration::from_millis(10);
const PAGE_WAIT: Duration = Duration::from_millis(5);

/// Tras una escritura, los cambios que lleguen antes de este tiempo esperan…
const MIN_GAP: Duration = Duration::from_secs(5);
/// …hasta que pase este rato sin más cambios.
const QUIET: Duration = Duration::from_millis(800);

pub struct OzoneKeyboard {
    transport: Box<dyn HidTransport>,
    procs: Box<dyn ProcessList + Send>,
    status: DeviceStatus,
    /// Falso en seco: no hay respuestas que leer.
    read_replies: bool,
    last_write: Option<Instant>,
    pending: Option<(Lighting, Instant)>,
    min_gap: Duration,
    quiet: Duration,
    /// Blanco elegido: compensa el tinte de los interruptores. 255,255,255 no cambia nada.
    white: Rgb,
    /// Blanco propio de algunas teclas, por posición de luz.
    keys: KeyFix,
    last: Option<Lighting>,
}

/// Lo que contesta el teclado al bloque de sesión. Si no coincide, no es un teclado conocido.
fn session_answer(d: &Page) -> u32 {
    let bytes = [d[12].wrapping_add(d[3]), d[63].wrapping_mul(8), d[6].wrapping_sub(d[13]), d[36] & 0xA5];
    u32::from_be_bytes(bytes) ^ 0x5471_1688
}

/// Contenido libre (el programa oficial manda bytes al azar).
fn session_block() -> Page {
    std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
}

fn record(fx: u8, color: Rgb, rainbow: bool, brightness: u8) -> [u8; RECORD] {
    let speed = if fx == FX_CUSTOM { 0 } else { SPEED };
    let direction = if fx == FX_VERTICAL_WAVE { 3 } else { 0 };
    [fx, color.r, color.g, color.b, 0, 0, 0, 0, rainbow as u8, brightness, speed, direction, 0, 0, 0xAA, 0x55]
}

/// Registro de fábrica de cada efecto, como lo manda el programa oficial.
fn default_record(fx: u8) -> [u8; RECORD] {
    let color = if fx == FX_CUSTOM { Rgb::default() } else { Rgb::new(0, 0, 0xFF) };
    let plain = matches!(fx, FX_STATIC | FX_COLORS | FX_BREATHING | FX_SPECTRUM | FX_CUSTOM);
    record(fx, color, !plain, LEVEL_MAX)
}

/// Tabla completa: 20 efectos, color de cada tecla (a cero) y efecto activo.
fn lighting_table(l: &Lighting) -> [Page; TABLE_PAGES] {
    let l = l.clamped();
    // 1–100 % → 1–16; un brillo bajo no apaga.
    let level = (l.brightness as u16 * LEVEL_MAX as u16).div_ceil(100) as u8;
    let active = match l.effect.native() {
        Effect::Static => record(FX_STATIC, l.color, false, level),
        Effect::Breathing => record(FX_BREATHING, l.color, false, level),
        Effect::Off => record(FX_STATIC, Rgb::default(), false, 0),
        _ => record(FX_SPECTRUM, l.color, false, level),
    };
    let mut table = [0u8; TABLE_PAGES * PAGE];
    for (slot, fx) in (FX_STATIC..=FX_LAST).chain([FX_CUSTOM]).enumerate() {
        let r = if fx == active[0] { active } else { default_record(fx) };
        table[slot * RECORD..(slot + 1) * RECORD].copy_from_slice(&r);
    }
    for k in 0..KEYS {
        table[KEYS_OFFSET + k * 4] = 0x80;
    }
    table[ACTIVE_OFFSET..ACTIVE_OFFSET + RECORD].copy_from_slice(&active);
    std::array::from_fn(|i| std::array::from_fn(|j| table[i * PAGE + j]))
}

/// Teclas con luz propia en el Battle Royale español (ISO, sin teclado numérico):
/// (código de tecla de Windows, posición en la tabla de luces, nombre). Fn no tiene código (0).
/// La posición es fila × 18 + columna de la matriz, según el `KeyboardIDMapping.xml` del programa
/// oficial (vía ozone-desktop, `keyboard_map.rs`); coincide con revenant-rgb y hexblade en las
/// teclas comunes. Alt Gr va antes que Ctrl izquierda: Windows marca las dos al pulsar Alt Gr.
pub const LED_KEYS: [(u16, u8, &str); 88] = [
    (0x1B, 1, "Esc"), (0x70, 2, "F1"), (0x71, 3, "F2"), (0x72, 4, "F3"), (0x73, 5, "F4"), (0x74, 6, "F5"), (0x75, 7, "F6"),
    (0x76, 8, "F7"), (0x77, 9, "F8"), (0x78, 10, "F9"), (0x79, 11, "F10"), (0x7A, 12, "F11"), (0x7B, 13, "F12"),
    (0x2C, 112, "Impr Pant"), (0x91, 113, "Bloq Despl"), (0x13, 115, "Pausa"),
    (0xDC, 19, "º"), (0x31, 20, "1"), (0x32, 21, "2"), (0x33, 22, "3"), (0x34, 23, "4"), (0x35, 24, "5"), (0x36, 25, "6"),
    (0x37, 26, "7"), (0x38, 27, "8"), (0x39, 28, "9"), (0x30, 29, "0"), (0xDB, 30, "'"), (0xDD, 31, "¡"),
    (0x08, 103, "Retroceso"), (0x2D, 116, "Insert"), (0x24, 117, "Inicio"), (0x21, 118, "Re Pág"),
    (0x09, 37, "Tab"), (0x51, 38, "Q"), (0x57, 39, "W"), (0x45, 40, "E"), (0x52, 41, "R"), (0x54, 42, "T"), (0x59, 43, "Y"),
    (0x55, 44, "U"), (0x49, 45, "I"), (0x4F, 46, "O"), (0x50, 47, "P"), (0xBA, 48, "`"), (0xBB, 49, "+"),
    (0x0D, 85, "Intro"), (0x2E, 119, "Supr"), (0x23, 120, "Fin"), (0x22, 121, "Av Pág"),
    (0x14, 55, "Bloq Mayús"), (0x41, 56, "A"), (0x53, 57, "S"), (0x44, 58, "D"), (0x46, 59, "F"), (0x47, 60, "G"),
    (0x48, 61, "H"), (0x4A, 62, "J"), (0x4B, 63, "K"), (0x4C, 64, "L"), (0xC0, 65, "Ñ"), (0xDE, 66, "´"), (0xBF, 110, "Ç"),
    (0xA0, 73, "Mayús izquierda"), (0xE2, 111, "< >"), (0x5A, 74, "Z"), (0x58, 75, "X"), (0x43, 76, "C"), (0x56, 77, "V"),
    (0x42, 78, "B"), (0x4E, 79, "N"), (0x4D, 80, "M"), (0xBC, 81, ","), (0xBE, 82, "."), (0xBD, 83, "-"),
    (0xA1, 84, "Mayús derecha"), (0x26, 101, "Flecha arriba"),
    (0xA5, 95, "Alt Gr"), (0xA2, 91, "Ctrl izquierda"), (0x5B, 92, "Windows"), (0xA4, 93, "Alt"), (0x20, 94, "Espacio"),
    (0, 96, "Fn"), (0x5D, 97, "Menú"), (0xA3, 98, "Ctrl derecha"), (0x25, 99, "Flecha izquierda"), (0x28, 100, "Flecha abajo"),
    (0x27, 102, "Flecha derecha"),
];

/// Posición de luz de la tecla que tiene ese código de Windows.
pub fn led_of(vk: u16) -> Option<u8> {
    LED_KEYS.iter().find(|k| k.0 == vk && vk != 0).map(|k| k.1)
}

/// Ajustes tecla a tecla: color pintado, blanco propio, brillo propio (0–100) y brillo de las que no lo tienen.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyFix {
    /// Color pintado a mano; las demás teclas llevan el del teclado.
    colour: BTreeMap<u8, Rgb>,
    white: BTreeMap<u8, Rgb>,
    level: BTreeMap<u8, u8>,
    rest: u8,
}

impl Default for KeyFix {
    fn default() -> Self {
        KeyFix { colour: BTreeMap::new(), white: BTreeMap::new(), level: BTreeMap::new(), rest: 100 }
    }
}

impl KeyFix {
    fn any(&self) -> bool {
        !self.colour.is_empty() || !self.white.is_empty() || !self.level.is_empty() || self.rest < 100
    }
}

/// Tabla que se manda: en color fijo y con teclas ajustadas una a una, el modo «a medida» con el
/// blanco de cada tecla; si no, la de siempre con el blanco general.
fn table_for(l: &Lighting, white: Rgb, keys: &KeyFix) -> [Page; TABLE_PAGES] {
    let l = l.clamped();
    let own = l.effect == Effect::Static && l.brightness > 0 && keys.any();
    let mut pages = lighting_table(&Lighting { color: crate::msi::corrected(l.color, white), ..l });
    if own {
        let level = (l.brightness as u16 * LEVEL_MAX as u16).div_ceil(100) as u8;
        let active = record(FX_CUSTOM, Rgb::default(), false, level);
        let mut put = |at: usize, bytes: &[u8]| {
            for (i, b) in bytes.iter().enumerate() {
                pages[(at + i) / PAGE][(at + i) % PAGE] = *b;
            }
        };
        // El registro 20 de la tabla es el del modo a medida; el activo es una copia.
        put(19 * RECORD, &active);
        put(ACTIVE_OFFSET, &active);
        for k in 0..KEYS {
            let colour = keys.colour.get(&(k as u8)).copied().unwrap_or(l.color);
            let c = crate::msi::corrected(colour, keys.white.get(&(k as u8)).copied().unwrap_or(white));
            let level = keys.level.get(&(k as u8)).copied().unwrap_or(keys.rest) as u32;
            let s = |v: u8| ((v as u32 * level + 50) / 100) as u8;
            put(KEYS_OFFSET + k * 4, &[0x80, s(c.r), s(c.g), s(c.b)]);
        }
    }
    pages
}

impl OzoneKeyboard {
    pub fn new(transport: Box<dyn HidTransport>, procs: Box<dyn ProcessList + Send>) -> OzoneKeyboard {
        let mut d = OzoneKeyboard {
            transport,
            procs,
            status: DeviceStatus::Ok,
            read_replies: true,
            last_write: None,
            pending: None,
            min_gap: MIN_GAP,
            quiet: QUIET,
            white: Rgb::new(255, 255, 255),
            keys: KeyFix::default(),
            last: None,
        };
        d.check_app();
        d
    }

    /// Para el modo en seco: manda la secuencia entera sin leer ni comprobar respuestas.
    pub fn write_only(mut self) -> OzoneKeyboard {
        self.read_replies = false;
        self
    }

    fn check_app(&mut self) -> Option<&'static str> {
        let app = blocking_app(&OZONE, self.procs.as_ref());
        match (app, self.status) {
            (Some(a), _) => self.status = DeviceStatus::Blocked(a),
            (None, DeviceStatus::Blocked(_)) => self.status = DeviceStatus::Ok,
            _ => {}
        }
        app
    }

    fn send(&mut self, page: &Page) -> Result<(), DeviceError> {
        let mut report = [0u8; REPORT_LEN];
        report[1..].copy_from_slice(page);
        self.transport.send_feature(&report)
    }

    fn send_data(&mut self, page: &Page) -> Result<(), DeviceError> {
        self.send(page)?;
        self.pause(PAGE_WAIT);
        Ok(())
    }

    fn pause(&self, d: Duration) {
        if self.read_replies {
            std::thread::sleep(d);
        }
    }

    /// Manda una orden y espera su confirmación. Devuelve la suma que trae la respuesta.
    fn command(&mut self, op: u8, pages: u8) -> Result<u32, DeviceError> {
        let mut page = [0u8; PAGE];
        (page[0], page[1], page[8]) = (0x04, op, pages);
        self.send(&page)?;
        if !self.read_replies {
            return Ok(0);
        }
        for _ in 0..ACK_TRIES {
            self.pause(ACK_WAIT);
            let r = self.transport.get_feature(0, REPORT_LEN)?;
            if r.len() >= 9 && r[1..5] == [0x04, op, 0x00, 0x01] {
                return Ok(u32::from_le_bytes([r[5], r[6], r[7], r[8]]));
            }
        }
        Err(DeviceError::UnexpectedResponse(format!("el teclado no confirma la orden {op:#04x}")))
    }

    fn check(&mut self, expected: u32) -> Result<(), DeviceError> {
        let got = self.command(OP_CHECK, 0)?;
        if self.read_replies && got != expected {
            return Err(DeviceError::UnexpectedResponse(format!("suma {got:#010x}, se esperaba {expected:#010x}")));
        }
        Ok(())
    }

    fn write_table(&mut self, table: &[Page]) -> Result<(), DeviceError> {
        let session = session_block();
        self.command(OP_SESSION, 0)?;
        self.send_data(&session)?;
        self.check(session_answer(&session))?;
        self.command(OP_LIGHTING, table.len() as u8)?;
        for page in table {
            self.send_data(page)?;
        }
        self.check(table.iter().flatten().map(|b| *b as u32).sum())?;
        let mut finish = [0u8; PAGE];
        (finish[0], finish[1]) = (0x04, OP_FINISH);
        self.send(&finish)
    }

    /// La luz con el blanco general ajustado.
    #[cfg(test)]
    fn trimmed(&self, l: &Lighting) -> Lighting {
        Lighting { color: crate::msi::corrected(l.color, self.white), ..*l }
    }

    fn write_now(&mut self, l: &Lighting) -> Result<(), DeviceError> {
        self.pending = None;
        if let Some(app) = self.check_app() {
            return Err(DeviceError::OfficialAppRunning(app));
        }
        let r = self.write_table(&table_for(l, self.white, &self.keys));
        self.last_write = Some(Instant::now());
        self.status = match &r {
            Err(DeviceError::Disconnected) | Err(DeviceError::Io(_)) => DeviceStatus::Disconnected,
            _ => DeviceStatus::Ok,
        };
        r
    }
}

impl Device for OzoneKeyboard {
    fn id(&self) -> DeviceId {
        DeviceId("ozone-keyboard".into())
    }
    fn name(&self) -> String {
        "Ozone Battle Royale".into()
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    /// Sin sensores. Como se llama cada poco, aquí se manda el cambio de luz que esté esperando.
    fn discard_pending(&mut self) {
        self.pending = None;
    }
    fn sensors(&mut self) -> Vec<Sensor> {
        if matches!(self.status, DeviceStatus::Blocked(_)) {
            self.check_app();
        }
        if let Some((l, at)) = self.pending {
            if at.elapsed() >= self.quiet {
                // Si falla, queda reflejado en el estado.
                let _ = self.write_now(&l);
            }
        }
        vec![]
    }
    fn lighting_effects(&self) -> &'static [Effect] {
        &[Effect::Static, Effect::Breathing, Effect::ColorCycle, Effect::Off]
    }
    /// El primer cambio se manda en el acto. Los que lleguen en los 5 s siguientes se juntan y solo
    /// se manda el último, desde `sensors`, cuando dejan de llegar.
    fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
        self.last = Some(*l);
        if let Some(app) = self.check_app() {
            self.pending = None;
            return Err(DeviceError::OfficialAppRunning(app));
        }
        if self.last_write.is_some_and(|t| t.elapsed() < self.min_gap) {
            self.pending = Some((*l, Instant::now()));
            return Ok(());
        }
        self.write_now(l)
    }
    fn settings(&mut self) -> Vec<Setting> {
        [("r", "rojo", self.white.r), ("g", "verde", self.white.g), ("b", "azul", self.white.b)]
            .into_iter()
            .map(|(ch, what, v)| Setting {
                key: format!("white_{ch}"),
                label: format!("Blanco · {what}"),
                value: SettingValue::Int(v as i64),
                options: SettingOptions::Range { min: 0, max: 255, step: 1 },
            })
            .collect()
    }
    /// Los colores pintados son de cada perfil. Sin última luz, cargar los ajustes no escribe nada
    /// y la tabla sale una sola vez, ya con todo.
    fn new_profile(&mut self) -> bool {
        self.keys.colour.clear();
        self.last = None;
        self.pending = None;
        true
    }
    /// Guarda el ajuste y vuelve a mandar la última luz (con la misma espera que cualquier cambio).
    fn apply_setting(&mut self, key: &str, v: &SettingValue) -> Result<(), DeviceError> {
        if key == "paint" || key.starts_with("color_") {
            let SettingValue::Choice(s) = v else { return Err(DeviceError::Unsupported) };
            let led = |k: &str| k.parse::<u8>().ok().filter(|k| (*k as usize) < KEYS).ok_or(DeviceError::Unsupported);
            let hex = |h: &str| Rgb::from_hex(h).map_err(|_| DeviceError::Unsupported);
            if let Some(k) = key.strip_prefix("color_") {
                // Una tecla, como se guarda en el perfil ("" = sin color propio).
                let k = led(k)?;
                if s.is_empty() {
                    self.keys.colour.remove(&k);
                } else {
                    self.keys.colour.insert(k, hex(s)?);
                }
            } else {
                // Todas de golpe, "56=#FF0000 57=#00FF00": así un grupo es una sola escritura.
                let mut all = BTreeMap::new();
                for part in s.split_whitespace() {
                    let (k, h) = part.split_once('=').ok_or(DeviceError::Unsupported)?;
                    all.insert(led(k)?, hex(h)?);
                }
                self.keys.colour = all;
            }
            return match self.last {
                Some(l) => self.set_lighting(&l),
                None => Ok(()),
            };
        }
        if let Some(k) = key.strip_prefix("key_") {
            // Blanco propio de una tecla ("#RRGGBB"), o vacío para quitárselo.
            let k: u8 = k.parse().ok().filter(|k| (*k as usize) < KEYS).ok_or(DeviceError::Unsupported)?;
            let SettingValue::Choice(hex) = v else { return Err(DeviceError::Unsupported) };
            if hex.is_empty() {
                self.keys.white.remove(&k);
            } else {
                self.keys.white.insert(k, Rgb::from_hex(hex).map_err(|_| DeviceError::Unsupported)?);
            }
            return match self.last {
                Some(l) => self.set_lighting(&l),
                None => Ok(()),
            };
        }
        if let Some(k) = key.strip_prefix("level_") {
            // Brillo propio de una tecla (0–100, o vacío para quitárselo) o el del resto.
            let level = match v {
                SettingValue::Int(n) => Some((*n).clamp(0, 100) as u8),
                SettingValue::Choice(s) if s.is_empty() => None,
                _ => return Err(DeviceError::Unsupported),
            };
            if k == "rest" {
                self.keys.rest = level.unwrap_or(100);
            } else {
                let k: u8 = k.parse().ok().filter(|k| (*k as usize) < KEYS).ok_or(DeviceError::Unsupported)?;
                match level {
                    Some(n) => self.keys.level.insert(k, n),
                    None => self.keys.level.remove(&k),
                };
            }
            return match self.last {
                Some(l) => self.set_lighting(&l),
                None => Ok(()),
            };
        }
        let SettingValue::Int(n) = v else { return Err(DeviceError::Unsupported) };
        let n = (*n).clamp(0, 255) as u8;
        match key {
            "white_r" => self.white.r = n,
            "white_g" => self.white.g = n,
            "white_b" => self.white.b = n,
            _ => return Err(DeviceError::Unsupported),
        }
        match self.last {
            Some(l) => self.set_lighting(&l),
            None => Ok(()),
        }
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        Some(&OZONE)
    }
}

/// Interfaz 0 (teclado, página 0x0001 uso 0x0006): lleva el informe de característica de 64 bytes.
/// La interfaz 1 tiene otra colección con la misma página y uso; esa no vale.
fn find(infos: &[HidInfo]) -> Option<&HidInfo> {
    infos.iter().find(|i| i.vid == 0x0C45 && i.pid == 0x8006 && i.interface == 0 && i.usage_page == 0x0001 && i.usage == 0x0006)
}

pub fn detect_ozone(infos: &[HidInfo], dry_run: bool) -> Option<OzoneKeyboard> {
    let t = open_hid(find(infos)?, dry_run).ok()?;
    let k = OzoneKeyboard::new(t, Box::new(SystemProcesses));
    Some(if dry_run { k.write_only() } else { k })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::FakeTransport;
    use hub_core::{DeviceError, Effect, Rgb};

    struct Procs(Vec<&'static str>);
    impl ProcessList for Procs {
        fn running(&self) -> Vec<String> {
            self.0.iter().map(|s| s.to_string()).collect()
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Fault {
        None,
        Silent,
        WrongSession,
        WrongSum,
    }

    /// Teclado simulado: contesta como el real (capturas del programa oficial).
    struct FakeKeyboard {
        fake: FakeTransport,
        fault: Fault,
        reply: Vec<u8>,
        /// Datos recibidos desde la última orden y si son del bloque de sesión.
        data: Vec<u8>,
        session: bool,
        pages_left: usize,
    }

    impl HidTransport for FakeKeyboard {
        fn write(&mut self, _: &[u8]) -> Result<usize, DeviceError> {
            panic!("el teclado solo usa informes de característica");
        }
        fn read_timeout(&mut self, _: &mut [u8], _: i32) -> Result<usize, DeviceError> {
            panic!("no se leen pulsaciones");
        }
        fn send_feature(&mut self, d: &[u8]) -> Result<(), DeviceError> {
            self.fake.send_feature(d)?;
            assert_eq!((d.len(), d[0]), (65, 0));
            if self.pages_left > 0 {
                self.pages_left -= 1;
                self.data.extend(&d[1..]);
                return Ok(());
            }
            assert_eq!(d[1], 0x04);
            self.reply = d.to_vec();
            self.reply[4] = 1;
            match d[2] {
                0xAB => (self.session, self.pages_left, self.data) = (true, 1, vec![]),
                0x13 => (self.session, self.pages_left, self.data) = (false, d[9] as usize, vec![]),
                0x02 => {
                    let mut sum = if self.session {
                        session_answer(self.data.as_slice().try_into().unwrap())
                    } else {
                        self.data.iter().map(|b| *b as u32).sum()
                    };
                    if self.fault == if self.session { Fault::WrongSession } else { Fault::WrongSum } {
                        sum ^= 1;
                    }
                    self.reply[5..9].copy_from_slice(&sum.to_le_bytes());
                }
                0xF0 => {}
                op => panic!("orden inesperada {op:#04x}"),
            }
            Ok(())
        }
        fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>, DeviceError> {
            assert_eq!((id, len), (0, 65));
            if self.fault == Fault::Silent {
                return Ok(vec![0; 65]);
            }
            Ok(self.reply.clone())
        }
    }

    fn keyboard(fault: Fault, procs: Vec<&'static str>) -> (OzoneKeyboard, FakeTransport) {
        let fake = FakeTransport::default();
        let k = FakeKeyboard { fake: fake.clone(), fault, reply: vec![0; 65], data: vec![], session: false, pages_left: 0 };
        (OzoneKeyboard::new(Box::new(k), Box::new(Procs(procs))), fake)
    }

    fn sent(f: &FakeTransport) -> Vec<Vec<u8>> {
        f.handle().lock().unwrap().features_sent.clone()
    }

    /// Última tabla de luces enviada.
    fn sent_table(f: &FakeTransport) -> Vec<u8> {
        let s = sent(f);
        s[s.len() - 20..s.len() - 2].iter().flat_map(|r| r[1..].to_vec()).collect()
    }

    fn light(effect: Effect, color: (u8, u8, u8), brightness: u8) -> Lighting {
        Lighting { effect, color: Rgb::new(color.0, color.1, color.2), brightness }
    }

    fn command(op: u8, pages: u8) -> Vec<u8> {
        let mut c = vec![0u8; 65];
        (c[1], c[2], c[9]) = (0x04, op, pages);
        c
    }

    /// Bloque y respuesta reales: revenant-rgb, research/capture_static_b4.txt.
    #[test]
    fn session_answer_matches_real_capture() {
        let block: Page = [
            0x12, 0x93, 0x13, 0x3b, 0xbb, 0x84, 0xc1, 0xf0, 0x9e, 0x10, 0xb6, 0x86, 0xc0, 0x3f, 0xaa, 0x62, 0x40, 0xc2, 0x5e,
            0xd5, 0x7f, 0x84, 0xdd, 0x4b, 0x83, 0x81, 0x01, 0xc5, 0x9e, 0xdb, 0x3a, 0x89, 0x4a, 0x2a, 0x8b, 0x17, 0x58, 0x14,
            0xd5, 0x60, 0x4a, 0x1f, 0x58, 0x33, 0xfd, 0xc2, 0x77, 0xf8, 0x8b, 0xc2, 0xbb, 0xa0, 0x6f, 0xbc, 0x1b, 0xdc, 0xea,
            0xfd, 0x7b, 0x8d, 0xa6, 0x9a, 0x72, 0x7c,
        ];
        assert_eq!(session_answer(&block).to_le_bytes(), [0x88, 0x94, 0x91, 0xaf]);
    }

    /// Mismo ajuste que la captura (fijo, 5AFFFF, brillo 4). Allí la respiración también era 5AFFFF; aquí, azul de fábrica.
    #[test]
    fn static_table_matches_real_capture() {
        let t = lighting_table(&light(Effect::Static, (0x5A, 0xFF, 0xFF), 25));
        let active = [0x01, 0x5a, 0xff, 0xff, 0, 0, 0, 0, 0, 0x04, 0x0c, 0, 0, 0, 0xaa, 0x55];
        assert_eq!(&t[0][..16], &active);
        assert_eq!(&t[0][16..32], &[0x02, 0, 0, 0xff, 0, 0, 0, 0, 1, 0x10, 0x0c, 0, 0, 0, 0xaa, 0x55]);
        assert_eq!(&t[1][16..32], &[0x06, 0, 0, 0xff, 0, 0, 0, 0, 0, 0x10, 0x0c, 0, 0, 0, 0xaa, 0x55]);
        assert_eq!(&t[2][16..32], &[0x0a, 0, 0, 0xff, 0, 0, 0, 0, 1, 0x10, 0x0c, 3, 0, 0, 0xaa, 0x55]);
        assert_eq!(&t[4][48..], &[0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0x10, 0, 0, 0, 0, 0xaa, 0x55]);
        assert!(t[5..8].iter().flatten().all(|b| *b == 0));
        assert!(t[8..17].iter().flat_map(|p| p.chunks(4)).all(|k| k == [0x80, 0, 0, 0]));
        assert_eq!(&t[17][..16], &active);
        assert!(t[17][16..].iter().all(|b| *b == 0));
        // Suma confirmada por el teclado en la captura, menos la diferencia del registro de respiración.
        let sum: u32 = t.iter().flatten().map(|b| *b as u32).sum();
        assert_eq!(sum, 0x785B - (0x5A + 0xFF));
    }

    fn flat(t: &[Page; TABLE_PAGES]) -> Vec<u8> {
        t.iter().flatten().copied().collect()
    }

    #[test]
    fn the_led_map_covers_the_spanish_layout_without_repeats() {
        assert_eq!(LED_KEYS.len(), 88);
        for (i, a) in LED_KEYS.iter().enumerate() {
            assert!((a.1 as usize) < KEYS);
            for b in &LED_KEYS[i + 1..] {
                assert!(a.1 != b.1 && (a.0 != b.0 || a.0 == 0) && a.2 != b.2, "{a:?} / {b:?}");
            }
        }
        for (vk, led) in [(0x1B, 1), (0x41, 56), (0x7B, 13), (0xBF, 110), (0xE2, 111), (0x0D, 85), (0x08, 103), (0x26, 101), (0x20, 94), (0xC0, 65), (0x2C, 112)] {
            assert_eq!(led_of(vk), Some(led), "{vk:#x}");
        }
        assert_eq!(led_of(0), None, "Fn no se puede pulsar para elegirla");
        assert_eq!(LED_KEYS.iter().find(|k| k.2 == "Fn").map(|k| k.1), Some(96));
        let pos = |vk| LED_KEYS.iter().position(|k| k.0 == vk).unwrap();
        assert!(pos(0xA5) < pos(0xA2), "Alt Gr antes que Ctrl izquierda");
    }

    #[test]
    fn keys_with_their_own_white_use_the_custom_mode() {
        let white = light(Effect::Static, (255, 255, 255), 100);
        let keys = KeyFix { white: BTreeMap::from([(56u8, Rgb::new(100, 255, 255))]), ..Default::default() };
        let t = flat(&table_for(&white, Rgb::new(200, 255, 255), &keys));
        let custom = [0x80, 0, 0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 0, 0xAA, 0x55];
        assert_eq!(t[ACTIVE_OFFSET..ACTIVE_OFFSET + 16], custom, "efecto activo: teclas a medida, brillo al máximo");
        assert_eq!(t[0x130..0x140], custom);
        assert_eq!(t[KEYS_OFFSET + 56 * 4..KEYS_OFFSET + 57 * 4], [0x80, 100, 255, 255], "la tecla ajustada");
        assert_eq!(t[KEYS_OFFSET + 57 * 4..KEYS_OFFSET + 58 * 4], [0x80, 200, 255, 255], "las demás, con el blanco general");
        let red = flat(&table_for(&light(Effect::Static, (255, 0, 0), 50), Rgb::new(200, 255, 255), &keys));
        assert_eq!(red[KEYS_OFFSET + 56 * 4..KEYS_OFFSET + 57 * 4], [0x80, 255, 0, 0], "un color puro no cambia");
        assert_eq!(red[ACTIVE_OFFSET + 9], 8, "el brillo sigue el elegido");
    }

    #[test]
    fn painted_keys_have_their_colour_with_their_own_trim() {
        let blue = light(Effect::Static, (0, 0, 255), 100);
        let keys = KeyFix {
            colour: BTreeMap::from([(56u8, Rgb::new(255, 0, 0)), (57, Rgb::new(255, 255, 255)), (58, Rgb::new(0, 0, 0))]),
            white: BTreeMap::from([(57u8, Rgb::new(100, 255, 255))]),
            level: BTreeMap::from([(56u8, 50)]),
            ..Default::default()
        };
        let t = flat(&table_for(&blue, Rgb::new(255, 255, 255), &keys));
        let key = |k: usize| t[KEYS_OFFSET + k * 4 + 1..KEYS_OFFSET + k * 4 + 4].to_vec();
        assert_eq!(t[ACTIVE_OFFSET], FX_CUSTOM);
        assert_eq!((key(56), key(57), key(58), key(59)), (vec![128, 0, 0], vec![100, 255, 255], vec![0, 0, 0], vec![0, 0, 255]));
        let breath = light(Effect::Breathing, (0, 0, 255), 100);
        assert_eq!(flat(&table_for(&breath, Rgb::new(255, 255, 255), &keys))[ACTIVE_OFFSET], FX_BREATHING);
    }

    #[test]
    fn painting_many_keys_is_one_single_write() {
        let (mut d, f) = keyboard(Fault::None, vec![]);
        d.set_lighting(&light(Effect::Static, (0, 0, 255), 100)).unwrap();
        d.last_write = None;
        let before = f.handle().lock().unwrap().features_sent.len();
        d.apply_setting("paint", &SettingValue::Choice("56=#FF0000 57=#00FF00".into())).unwrap();
        let once = f.handle().lock().unwrap().features_sent.len() - before;
        assert_eq!(once, before, "una tabla, no una por tecla");
        assert_eq!(d.keys.colour, BTreeMap::from([(56, Rgb::new(255, 0, 0)), (57, Rgb::new(0, 255, 0))]));
        d.apply_setting("paint", &SettingValue::Choice("57=#0000FF".into())).unwrap();
        assert_eq!(d.keys.colour, BTreeMap::from([(57, Rgb::new(0, 0, 255))]), "la lista entera sustituye a la anterior");
        assert!(d.apply_setting("paint", &SettingValue::Choice("200=#FF0000".into())).is_err());
        assert!(d.apply_setting("paint", &SettingValue::Choice("56=rojo".into())).is_err());
        assert_eq!(d.keys.colour.len(), 1, "si algo está mal no cambia nada");
        d.apply_setting("color_60", &SettingValue::Choice("#010203".into())).unwrap();
        d.apply_setting("color_57", &SettingValue::Choice("".into())).unwrap();
        assert_eq!(d.keys.colour, BTreeMap::from([(60, Rgb::new(1, 2, 3))]));
    }

    #[test]
    fn another_profile_does_not_inherit_the_painted_keys() {
        use hub_core::{Profile, ProfileStore};
        let (mut d, f) = keyboard(Fault::None, vec![]);
        let p = |name: &str, own: &[(&str, &str)]| Profile {
            name: name.into(),
            lighting: BTreeMap::from([("*".to_string(), light(Effect::Static, (0, 0, 255), 100))]),
            settings: BTreeMap::from([("ozone-keyboard".to_string(), own.iter().map(|(k, v)| (k.to_string(), SettingValue::Choice(v.to_string()))).collect())]),
        };
        let mut s = ProfileStore { active: "A".into(), profiles: vec![p("A", &[("color_56", "#FF0000"), ("color_57", "#00FF00")]), p("B", &[])] };
        let on = std::collections::BTreeSet::from(["ozone-keyboard".to_string()]);
        d.min_gap = Duration::ZERO;
        let mut devs: Vec<Box<dyn Device>> = vec![Box::new(d)];
        assert!(crate::registry::apply_profile(&mut devs, &s, &on).is_empty());
        let first = sent_table(&f);
        assert_eq!(first[KEYS_OFFSET + 56 * 4..KEYS_OFFSET + 57 * 4], [0x80, 255, 0, 0]);
        assert_eq!(f.handle().lock().unwrap().features_sent.len(), 24, "al cargar un perfil se escribe una vez, ya con sus colores");
        s.active = "B".into();
        crate::registry::apply_profile(&mut devs, &s, &on);
        assert_eq!(sent_table(&f)[ACTIVE_OFFSET], FX_STATIC);
    }

    #[test]
    fn without_own_keys_or_in_an_animated_effect_nothing_changes() {
        let white = light(Effect::Static, (255, 255, 255), 100);
        let trimmed = light(Effect::Static, (200, 255, 255), 100);
        assert_eq!(table_for(&white, Rgb::new(200, 255, 255), &KeyFix::default()), lighting_table(&trimmed));
        let keys = KeyFix { white: BTreeMap::from([(56u8, Rgb::new(100, 255, 255))]), ..Default::default() };
        let breath = light(Effect::Breathing, (255, 255, 255), 100);
        assert_eq!(flat(&table_for(&breath, Rgb::new(255, 255, 255), &keys))[ACTIVE_OFFSET], FX_BREATHING, "respirar usa el efecto del teclado");
        let off = light(Effect::Off, (255, 255, 255), 0);
        assert_eq!(table_for(&off, Rgb::new(255, 255, 255), &keys), lighting_table(&off));
    }

    #[test]
    fn a_dim_key_keeps_its_light_while_the_rest_go_down() {
        let white = light(Effect::Static, (200, 100, 0), 100);
        let keys = KeyFix { level: BTreeMap::from([(56u8, 100)]), rest: 50, ..Default::default() };
        let t = flat(&table_for(&white, Rgb::new(255, 255, 255), &keys));
        assert_eq!(t[ACTIVE_OFFSET], FX_CUSTOM);
        assert_eq!(t[KEYS_OFFSET + 56 * 4..KEYS_OFFSET + 57 * 4], [0x80, 200, 100, 0], "la apagada, entera");
        assert_eq!(t[KEYS_OFFSET + 57 * 4..KEYS_OFFSET + 58 * 4], [0x80, 100, 50, 0], "el resto, a la mitad y del mismo color");
        let only_rest = KeyFix { rest: 80, ..Default::default() };
        assert_eq!(flat(&table_for(&white, Rgb::new(255, 255, 255), &only_rest))[ACTIVE_OFFSET], FX_CUSTOM);
    }

    #[test]
    fn key_levels_are_set_and_removed_through_settings() {
        let (mut d, _f) = keyboard(Fault::None, vec![]);
        d.apply_setting("level_56", &SettingValue::Int(70)).unwrap();
        d.apply_setting("level_57", &SettingValue::Int(500)).unwrap();
        d.apply_setting("level_rest", &SettingValue::Int(85)).unwrap();
        assert_eq!((d.keys.level.clone(), d.keys.rest), (BTreeMap::from([(56, 70), (57, 100)]), 85));
        d.apply_setting("level_56", &SettingValue::Choice("".into())).unwrap();
        assert_eq!(d.keys.level, BTreeMap::from([(57, 100)]), "vacío lo quita");
        assert!(d.apply_setting("level_200", &SettingValue::Int(50)).is_err());
        assert_eq!(d.settings().len(), 3);
    }

    #[test]
    fn a_key_white_is_set_and_removed_through_settings() {
        let (mut d, _f) = keyboard(Fault::None, vec![]);
        d.apply_setting("key_56", &SettingValue::Choice("#64FFFF".into())).unwrap();
        d.apply_setting("key_110", &SettingValue::Choice("#FFFF80".into())).unwrap();
        assert_eq!(d.keys.white, BTreeMap::from([(56, Rgb::new(100, 255, 255)), (110, Rgb::new(255, 255, 128))]));
        d.apply_setting("key_56", &SettingValue::Choice("".into())).unwrap();
        assert_eq!(d.keys.white.len(), 1, "vacío quita el ajuste de esa tecla");
        assert!(d.apply_setting("key_200", &SettingValue::Choice("#FFFFFF".into())).is_err(), "fuera de la tabla");
        assert!(d.apply_setting("key_5", &SettingValue::Choice("verde".into())).is_err());
        assert_eq!(d.settings().len(), 3, "las teclas no salen como barras en la tarjeta");
    }

    #[test]
    fn white_trim_changes_only_the_white_part() {
        let (mut d, _f) = keyboard(Fault::None, vec![]);
        let keys: Vec<String> = d.settings().into_iter().map(|s| s.key).collect();
        assert_eq!(keys, ["white_r", "white_g", "white_b"]);
        let white = light(Effect::Static, (255, 255, 255), 100);
        assert_eq!(d.trimmed(&white).color, Rgb::new(255, 255, 255), "de fábrica no toca nada");
        d.apply_setting("white_r", &SettingValue::Int(200)).unwrap();
        assert_eq!(d.trimmed(&white).color, Rgb::new(200, 255, 255));
        assert_eq!(d.trimmed(&light(Effect::Static, (255, 0, 0), 100)).color, Rgb::new(255, 0, 0), "el rojo puro no cambia");
        assert_eq!(d.settings()[0].value, SettingValue::Int(200));
        assert!(d.apply_setting("otra", &SettingValue::Int(1)).is_err());
    }

    #[test]
    fn changing_the_white_resends_the_last_light() {
        let (mut d, f) = keyboard(Fault::None, vec![]);
        d.min_gap = Duration::ZERO;
        d.set_lighting(&light(Effect::Static, (255, 255, 255), 100)).unwrap();
        let before = sent(&f).len();
        d.apply_setting("white_r", &SettingValue::Int(180)).unwrap();
        let all = sent(&f);
        assert!(all.len() > before, "se vuelve a mandar la tabla");
        assert!(all[before..].iter().any(|p| p.windows(4).any(|w| w == [FX_STATIC, 180, 255, 255])));
    }

    #[test]
    fn effects_and_brightness() {
        let active = |e, b| lighting_table(&light(e, (1, 2, 3), b))[17][..16].to_vec();
        assert_eq!(active(Effect::Breathing, 100), [7, 1, 2, 3, 0, 0, 0, 0, 0, 16, 12, 0, 0, 0, 0xAA, 0x55]);
        assert_eq!(active(Effect::ColorCycle, 50), [8, 1, 2, 3, 0, 0, 0, 0, 0, 8, 12, 0, 0, 0, 0xAA, 0x55]);
        assert_eq!(active(Effect::Off, 100), [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 12, 0, 0, 0, 0xAA, 0x55]);
        assert_eq!(active(Effect::Static, 1)[9], 1, "un brillo bajo no apaga");
        assert_eq!(active(Effect::Static, 0)[9], 0);
        let t = lighting_table(&light(Effect::Breathing, (1, 2, 3), 100));
        assert_eq!(t[1][32..48], t[17][..16], "el registro activo repite el del efecto");
    }

    #[test]
    fn full_sequence_like_the_official_app() {
        let (mut d, f) = keyboard(Fault::None, vec![]);
        let l = light(Effect::Static, (0xFF, 0, 0), 100);
        d.set_lighting(&l).unwrap();
        let s = sent(&f);
        assert_eq!(s.len(), 24);
        assert_eq!(s[0], command(0xAB, 0));
        assert_eq!(s[1][0], 0, "bloque de sesión, contenido libre");
        assert_eq!(s[2], command(0x02, 0));
        assert_eq!(s[3], command(0x13, 18));
        for (got, page) in s[4..22].iter().zip(lighting_table(&l)) {
            assert_eq!(got[0], 0);
            assert_eq!(got[1..], page);
        }
        assert_eq!(s[22], command(0x02, 0));
        assert_eq!(s[23], command(0xF0, 0));
        assert_eq!(d.status(), DeviceStatus::Ok);
    }

    #[test]
    fn unknown_keyboard_gets_no_table() {
        let l = light(Effect::Static, (1, 2, 3), 100);
        let (mut d, f) = keyboard(Fault::WrongSession, vec![]);
        assert!(matches!(d.set_lighting(&l), Err(DeviceError::UnexpectedResponse(_))));
        assert_eq!(sent(&f).len(), 3);
        let (mut d, f) = keyboard(Fault::Silent, vec![]);
        assert!(matches!(d.set_lighting(&l), Err(DeviceError::UnexpectedResponse(_))));
        assert_eq!(sent(&f).len(), 1);
    }

    #[test]
    fn wrong_checksum_is_an_error_and_is_not_finished() {
        let (mut d, f) = keyboard(Fault::WrongSum, vec![]);
        assert!(matches!(d.set_lighting(&light(Effect::Off, (0, 0, 0), 0)), Err(DeviceError::UnexpectedResponse(_))));
        assert_eq!(sent(&f).last().unwrap(), &command(0x02, 0));
    }

    /// En seco nada llega al teclado, así que no hay respuestas que esperar.
    #[test]
    fn dry_run_records_everything_without_reading() {
        let f = FakeTransport::default(); // get_feature daría Disconnected
        let mut d = OzoneKeyboard::new(Box::new(f.clone()), Box::new(Procs(vec![]))).write_only();
        d.set_lighting(&light(Effect::Static, (1, 2, 3), 100)).unwrap();
        assert_eq!(sent(&f).len(), 24);
    }

    #[test]
    fn blocked_when_official_app_running() {
        let (mut d, f) = keyboard(Fault::None, vec!["Ozone_BattleRoyale.exe"]);
        assert_eq!(d.status(), DeviceStatus::Blocked("Ozone"));
        assert_eq!(d.set_lighting(&light(Effect::Static, (1, 2, 3), 100)), Err(DeviceError::OfficialAppRunning("Ozone")));
        assert!(sent(&f).is_empty());
    }

    #[test]
    fn write_error_marks_disconnected() {
        let (mut d, f) = keyboard(Fault::None, vec![]);
        f.handle().lock().unwrap().fail_writes = true;
        assert!(d.set_lighting(&light(Effect::Static, (1, 2, 3), 100)).is_err());
        assert_eq!(d.status(), DeviceStatus::Disconnected);
    }

    #[test]
    fn picks_the_config_interface() {
        let info = |usage_page, usage, interface| HidInfo { vid: 0x0C45, pid: 0x8006, usage_page, usage, interface, path: String::new() };
        let all = [info(0x0001, 0x0006, 1), info(0xFFFF, 0x0001, 1), info(0x0001, 0x0006, 0)];
        assert_eq!(find(&all).map(|i| i.interface), Some(0));
        assert_eq!(find(&all[..2]), None);
    }

    /// Arrastrar un color manda muchos cambios: solo se escriben el primero y el último.
    #[test]
    fn rapid_changes_are_merged() {
        let (mut d, f) = keyboard(Fault::None, vec![]);
        for r in 1..=20 {
            d.set_lighting(&light(Effect::Static, (r, 0, 0), 100)).unwrap();
            assert!(d.sensors().is_empty());
        }
        assert_eq!(sent(&f).len(), 24, "los cambios siguen llegando: solo el primero");
        d.quiet = Duration::ZERO;
        d.sensors();
        d.sensors();
        let s = sent(&f);
        assert_eq!(s.len(), 48);
        assert_eq!(s[24 + 21][1..5], [1, 20, 0, 0], "gana el último color");
        d.min_gap = Duration::ZERO;
        d.set_lighting(&light(Effect::Off, (0, 0, 0), 0)).unwrap();
        assert_eq!(sent(&f).len(), 72, "pasado el tiempo, vuelve a ser inmediato");
    }

    /// Si lo desactivan con un cambio en espera, ese cambio ya no se manda.
    #[test]
    fn disabling_drops_the_waiting_write() {
        let (mut d, f) = keyboard(Fault::None, vec![]);
        d.set_lighting(&light(Effect::Static, (1, 0, 0), 100)).unwrap();
        d.set_lighting(&light(Effect::Static, (2, 0, 0), 100)).unwrap();
        assert_eq!(sent(&f).len(), 24);
        d.discard_pending();
        d.quiet = Duration::ZERO;
        d.sensors();
        assert_eq!(sent(&f).len(), 24, "nada más tras desactivarlo");
    }
}
