//! Refrigeración Lian Li Galahad II Trinity (0416:7373): luces y velocidad de bomba y ventiladores
//! por modos fijos. Ver docs/protocolos/lianli-galahad2.md.

use crate::apps::L_CONNECT;
use crate::cooling::{Auto, Curve, Plan, Speeds, FLOOR, SAFE};
use crate::conflict::{blocking_app, ProcessList, SystemProcesses};
use crate::transport::{open_hid, HidInfo, HidTransport};
use hub_core::{Device, DeviceError, DeviceId, DeviceStatus, Effect, Lighting, OfficialApp, Sensor, SensorKind, Setting, SettingOptions, SettingValue};
use std::time::Instant;

const REPORT_ID: u8 = 0x01;
const PACKET_LEN: usize = 64;
const HEADER_LEN: usize = 6;

// Las de velocidad se guardan en el aparato aunque se le quite la corriente, y no tiene protección
// térmica propia: solo se mandan los modos de `MODES`, con un mínimo y vigilando las vueltas.
const CMD_PUMP_SPEED: u8 = 0x8A;
const CMD_FAN_SPEED: u8 = 0x8B;
const CMD_HANDSHAKE: u8 = 0x81;
const CMD_PUMP_LIGHT: u8 = 0x83;
const CMD_FAN_LIGHT: u8 = 0x85;

const SCOPE_BOTH_RINGS: u8 = 2;
const MODE_RAINBOW_MORPH: u8 = 2;
const MODE_STATIC: u8 = 3;
const MODE_BREATHING: u8 = 4;
const SPEED_MODERATE: u8 = 2;
const FAN_LEDS: u8 = 24;

const REPLY_MS: i32 = 200;
/// Clave del ajuste de velocidad.
pub const COOLING: &str = "cooling";
/// Modo, % de la bomba y % de los ventiladores.
pub const MODES: [(&str, u8, u8); 3] = [("Silencioso", 60, 40), ("Normal", 75, 55), ("Máximo", 100, 100)];
/// Va cambiando entre los de `MODES` según la temperatura del procesador.
pub const AUTO: &str = "Automático";
/// Sigue la curva del usuario.
pub const CUSTOM: &str = "Personalizado";
/// Clave con la que se guarda la curva. Va antes que `COOLING` por orden alfabético: al poner un
/// perfil llega primero la curva y luego el modo, y así no pasa un momento por otra curva.
pub const CURVE: &str = "cooler_curve";
/// Sensores con el % mandado a la bomba y a los ventiladores.
pub const POWER: &str = "Potencia de la bomba";
pub const FAN_POWER: &str = "Potencia de los ventiladores";
/// Por debajo de estas rpm la bomba no está haciendo su trabajo (la más lenta gira a unas 2200).
pub const PUMP_MIN_RPM: u16 = 1200;
/// Lecturas seguidas (una por segundo) por debajo del mínimo antes de ponerla al máximo.
const PATIENCE: u8 = 8;
/// Tope de informes que se miran, por si llegan sin parar.
const MAX_READS: usize = 32;

type Temperature = Box<dyn FnMut() -> Option<f32> + Send>;

pub struct LianLiGalahad2 {
    transport: Box<dyn HidTransport>,
    procs: Box<dyn ProcessList + Send>,
    status: DeviceStatus,
    /// Modo de velocidad mandado por Nexo; `None` = sigue con la última que tuviera guardada.
    mode: Option<&'static str>,
    /// Siguiendo la temperatura, por puestos o con la curva.
    auto: Option<Auto>,
    curve: Curve,
    /// L-Connect ha estado abierto: hay que volver a mandar la velocidad.
    stale: bool,
    temperature: Temperature,
    /// Lecturas seguidas con la bomba demasiado lenta.
    slow: u8,
}

fn packet(cmd: u8, data: &[u8]) -> [u8; PACKET_LEN] {
    let mut p = [0u8; PACKET_LEN];
    p[0] = REPORT_ID;
    p[1] = cmd;
    p[5] = data.len() as u8;
    p[HEADER_LEN..HEADER_LEN + data.len()].copy_from_slice(data);
    p
}

/// Paquetes de velocidad (bomba y ventiladores). El primer dato, 0, es «no seguir a la placa base».
fn speed_packets(pump: u8, fan: u8) -> [[u8; PACKET_LEN]; 2] {
    [packet(CMD_PUMP_SPEED, &[0, pump.clamp(FLOOR.0, 100)]), packet(CMD_FAN_SPEED, &[0, fan.clamp(FLOOR.1, 100)])]
}

/// Paquetes de luz: primero la bomba y luego los ventiladores.
fn light_packets(l: &Lighting) -> [[u8; PACKET_LEN]; 2] {
    let l = l.clamped();
    let (mode, color, brightness) = match l.effect.native() {
        Effect::Static => (MODE_STATIC, l.color, l.brightness),
        Effect::Breathing => (MODE_BREATHING, l.color, l.brightness),
        Effect::Off => (MODE_STATIC, Default::default(), 0),
        _ => (MODE_RAINBOW_MORPH, l.color, l.brightness),
    };
    // El aparato solo tiene brillo 0–4; se redondea hacia arriba para que un brillo bajo no apague.
    let look = [mode, brightness.div_ceil(25), SPEED_MODERATE];
    let colors = [color.r, color.g, color.b].repeat(4);

    let mut pump = vec![SCOPE_BOTH_RINGS];
    pump.extend(look);
    pump.extend(&colors);
    pump.extend([0, 0, 0]); // dirección, apagado, fuente = el propio aparato

    let mut fan = look.to_vec();
    fan.extend(&colors);
    fan.extend([0, 0, 0, 0, FAN_LEDS]); // dirección, apagado, fuente, copiar la bomba, número de LED

    [packet(CMD_PUMP_LIGHT, &pump), packet(CMD_FAN_LIGHT, &fan)]
}

impl LianLiGalahad2 {
    pub fn new(transport: Box<dyn HidTransport>, procs: Box<dyn ProcessList + Send>) -> LianLiGalahad2 {
        let mut d = LianLiGalahad2 { transport, procs, status: DeviceStatus::Ok, mode: None, auto: None, curve: Curve::default(), stale: false, temperature: Box::new(|| None), slow: 0 };
        d.check_app();
        d
    }

    /// De dónde sale la temperatura del procesador para el modo automático.
    pub fn with_temperature(mut self, t: Temperature) -> LianLiGalahad2 {
        self.temperature = t;
        self
    }

    /// Nombre de la app oficial si está abierta; deja el estado al día.
    fn check_app(&mut self) -> Option<&'static str> {
        let app = blocking_app(&L_CONNECT, self.procs.as_ref());
        match (app, self.status) {
            (Some(a), _) => {
                self.status = DeviceStatus::Blocked(a);
                self.stale = true;
            }
            (None, DeviceStatus::Blocked(_)) => self.status = DeviceStatus::Ok,
            _ => {}
        }
        app
    }

    fn track<T>(&mut self, r: Result<T, DeviceError>) -> Result<T, DeviceError> {
        self.status = match &r {
            Err(DeviceError::Disconnected) | Err(DeviceError::Io(_)) => DeviceStatus::Disconnected,
            _ => DeviceStatus::Ok,
        };
        r
    }

    fn send_speeds(&mut self, (pump, fan): Speeds) -> Result<(), DeviceError> {
        let r = speed_packets(pump, fan).iter().try_for_each(|p| self.transport.write(p).map(|_| ()));
        self.track(r)?;
        (self.slow, self.stale) = (0, false);
        Ok(())
    }

    fn send_mode(&mut self, name: &str) -> Result<(), DeviceError> {
        let Some(&(name, pump, fan)) = MODES.iter().find(|m| m.0 == name) else { return Err(DeviceError::Unsupported) };
        self.send_speeds((pump, fan))?;
        self.mode = Some(name);
        Ok(())
    }

    /// Un paso del modo automático o de la curva.
    fn follow(&mut self, now: Instant) {
        let Some(a) = self.auto.as_mut() else { return };
        let changed = a.step((self.temperature)(), now).is_some();
        let speeds = a.speeds();
        // Si no llega, se repite en la siguiente lectura.
        if (changed || self.stale) && self.send_speeds(speeds).is_err() {
            self.stale = true;
        }
    }

    /// Otro programa de Nexo se encarga desde ahora: se suelta sin tocar la velocidad.
    pub fn hand_over(mut self) {
        self.auto = None;
    }

    /// Tras elegir un modo, si la bomba sigue sin girar lo suficiente la pone al máximo.
    fn watch_pump(&mut self, rpm: u16) {
        if (self.mode.is_none() && self.auto.is_none()) || rpm >= PUMP_MIN_RPM {
            self.slow = 0;
            return;
        }
        self.slow += 1;
        if self.slow >= PATIENCE {
            self.slow = 0;
            self.auto = None;
            let _ = self.send_mode("Máximo");
        }
    }

    /// (ventiladores, bomba) en rpm. `None` si no contesta a tiempo.
    fn read_rpm(&mut self) -> Result<Option<(u16, u16)>, DeviceError> {
        let mut buf = [0u8; PACKET_LEN];
        // Tira respuestas atrasadas para no dar un valor viejo.
        for _ in 0..MAX_READS {
            if self.transport.read_timeout(&mut buf, 0)? == 0 {
                break;
            }
        }
        self.transport.write(&packet(CMD_HANDSHAKE, &[]))?;
        for _ in 0..MAX_READS {
            let n = self.transport.read_timeout(&mut buf, REPLY_MS)?;
            if n == 0 {
                break;
            }
            if n >= HEADER_LEN + 4 && buf[0] == REPORT_ID && buf[1] == CMD_HANDSHAKE {
                return Ok(Some((u16::from_be_bytes([buf[6], buf[7]]), u16::from_be_bytes([buf[8], buf[9]]))));
            }
        }
        Ok(None)
    }
}

impl Device for LianLiGalahad2 {
    fn id(&self) -> DeviceId {
        DeviceId("lianli-galahad2".into())
    }
    fn name(&self) -> String {
        "Lian Li Galahad II Trinity".into()
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    /// Este modelo no tiene sensor de temperatura del líquido.
    fn sensors(&mut self) -> Vec<Sensor> {
        let rpm = if self.check_app().is_some() {
            None
        } else {
            let r = self.read_rpm();
            self.track(r).ok().flatten()
        };
        if let Some((_, pump)) = rpm {
            self.watch_pump(pump);
        }
        if matches!(self.status, DeviceStatus::Ok) {
            self.follow(Instant::now());
        }
        let sensor = |label: &str, v: Option<u16>| Sensor { label: label.into(), kind: SensorKind::Rpm, value: v.map(f32::from) };
        let mut out = vec![sensor("Bomba", rpm.map(|r| r.1)), sensor("Ventiladores", rpm.map(|r| r.0))];
        if let Some((pump, fan)) = self.auto.as_ref().map(Auto::speeds) {
            for (label, v) in [(POWER, pump), (FAN_POWER, fan)] {
                out.push(Sensor { label: label.into(), kind: SensorKind::Percent, value: Some(f32::from(v)) });
            }
        }
        out
    }
    fn lighting_effects(&self) -> &'static [Effect] {
        &[Effect::Static, Effect::Breathing, Effect::ColorCycle, Effect::Off]
    }
    fn fast_lighting(&self) -> bool {
        true // No tiene orden de guardar luces: mandarle colores seguidos no gasta memoria.
    }
    fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
        self.set_zones(&[*l, *l])
    }
    fn zones(&self) -> &'static [&'static str] {
        &["pump", "fans"]
    }
    fn set_zones(&mut self, l: &[Lighting]) -> Result<(), DeviceError> {
        let [pump, fans] = l else { return Err(DeviceError::Unsupported) };
        if let Some(app) = self.check_app() {
            return Err(DeviceError::OfficialAppRunning(app));
        }
        let r = [light_packets(pump)[0], light_packets(fans)[1]].iter().try_for_each(|p| self.transport.write(p).map(|_| ()));
        self.track(r)
    }
    fn settings(&mut self) -> Vec<Setting> {
        let now = match self.auto.as_ref().map(Auto::plan) {
            Some(Plan::Levels) => AUTO,
            Some(Plan::Curve(_)) => CUSTOM,
            None => self.mode.unwrap_or_default(),
        };
        vec![Setting {
            key: COOLING.into(),
            label: "Bomba y ventiladores".into(),
            value: SettingValue::Choice(now.into()),
            options: SettingOptions::Choices(std::iter::once(AUTO).chain(MODES.iter().map(|m| m.0)).chain([CUSTOM]).map(Into::into).collect()),
        }]
    }
    fn apply_setting(&mut self, key: &str, v: &SettingValue) -> Result<(), DeviceError> {
        let SettingValue::Choice(name) = v else { return Err(DeviceError::Unsupported) };
        if key == CURVE {
            self.curve = Curve::parse(name).ok_or(DeviceError::Unsupported)?;
            let curve = self.curve;
            if let Some(a) = self.auto.as_mut().filter(|a| matches!(a.plan(), Plan::Curve(c) if c != curve)) {
                let before = a.speeds();
                a.follow(Plan::Curve(curve));
                // Se manda en la siguiente lectura, y solo si L-Connect no está abierto.
                self.stale |= a.speeds() != before;
            }
            return Ok(());
        }
        if key != COOLING {
            return Err(DeviceError::Unsupported);
        }
        if let Some(app) = self.check_app() {
            return Err(DeviceError::OfficialAppRunning(app));
        }
        let plan = match name.as_str() {
            AUTO => Some(Plan::Levels),
            CUSTOM => Some(Plan::Curve(self.curve)),
            _ => None,
        };
        if let Some(plan) = plan {
            // Ya estaba: volver a poner el perfil no empieza de cero.
            if !self.stale && self.auto.as_ref().is_some_and(|a| a.plan() == plan) {
                return Ok(());
            }
            let a = Auto::new(plan, (self.temperature)(), Instant::now());
            self.send_speeds(a.speeds())?;
            self.auto = Some(a);
            return Ok(());
        }
        self.send_mode(name)?;
        self.auto = None;
        Ok(())
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        Some(&L_CONNECT)
    }
}

impl Drop for LianLiGalahad2 {
    /// Sin Nexo nadie mira la temperatura: el automático no la deja en silencio.
    fn drop(&mut self) {
        let Some((pump, fan)) = self.auto.as_ref().map(Auto::speeds) else { return };
        let safe = (pump.max(SAFE.0), fan.max(SAFE.1));
        if safe != (pump, fan) && self.check_app().is_none() {
            let _ = self.send_speeds(safe);
        }
    }
}

/// Interfaz de control (página 0xFF1B, uso 0x0091; es la interfaz 2). La 0xFF1C no se toca.
fn find(infos: &[HidInfo]) -> Option<&HidInfo> {
    infos.iter().find(|i| i.vid == 0x0416 && i.pid == 0x7373 && i.usage_page == 0xFF1B && i.usage == 0x0091)
}

pub fn detect_lianli(infos: &[HidInfo], dry_run: bool) -> Option<LianLiGalahad2> {
    let t = open_hid(find(infos)?, dry_run).ok()?;
    Some(LianLiGalahad2::new(t, Box::new(SystemProcesses)).with_temperature(Box::new(crate::cputemp::read)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::FakeTransport;
    use hub_core::{DeviceError, Effect, Lighting, Rgb, SensorKind, SettingValue};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct Procs(Arc<Mutex<Vec<&'static str>>>);
    impl ProcessList for Procs {
        fn running(&self) -> Vec<String> {
            self.0.lock().unwrap().iter().map(|s| s.to_string()).collect()
        }
    }

    #[test]
    fn takes_part_in_the_shared_animations() {
        let d = LianLiGalahad2::new(Box::new(FakeTransport::default()), Box::new(Procs(Arc::default())));
        assert!(d.fast_lighting(), "si no, respira a su ritmo y no con los demás");
    }

    /// Contesta `replies` solo después de recibir una pregunta, como el aparato real.
    struct Answering {
        fake: FakeTransport,
        replies: Vec<Vec<u8>>,
    }
    impl HidTransport for Answering {
        fn write(&mut self, data: &[u8]) -> Result<usize, DeviceError> {
            let n = self.fake.write(data)?;
            self.fake.handle().lock().unwrap().responses.extend(self.replies.iter().cloned());
            Ok(n)
        }
        fn send_feature(&mut self, d: &[u8]) -> Result<(), DeviceError> {
            self.fake.send_feature(d)
        }
        fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>, DeviceError> {
            self.fake.get_feature(id, len)
        }
        fn read_timeout(&mut self, buf: &mut [u8], ms: i32) -> Result<usize, DeviceError> {
            self.fake.read_timeout(buf, ms)
        }
    }

    fn with_replies(replies: Vec<Vec<u8>>, procs: Vec<&'static str>) -> (LianLiGalahad2, FakeTransport) {
        let fake = FakeTransport::default();
        let t = Answering { fake: fake.clone(), replies };
        (LianLiGalahad2::new(Box::new(t), Box::new(Procs(Arc::new(Mutex::new(procs))))), fake)
    }

    fn written(f: &FakeTransport) -> Vec<Vec<u8>> {
        f.handle().lock().unwrap().written.clone()
    }

    fn light(effect: Effect, brightness: u8) -> Lighting {
        Lighting { effect, color: Rgb::new(0x11, 0x22, 0x33), brightness }
    }

    /// Paquete de 64 bytes: `head` y el resto a cero.
    fn packet(head: &[u8]) -> Vec<u8> {
        let mut p = head.to_vec();
        p.resize(64, 0);
        p
    }

    fn reply(fan: u16, pump: u16) -> Vec<u8> {
        let (f, p) = (fan.to_be_bytes(), pump.to_be_bytes());
        packet(&[0x01, 0x81, 0, 0, 0, 4, f[0], f[1], p[0], p[1]])
    }

    #[test]
    fn static_color_exact_packets() {
        let (mut d, f) = with_replies(vec![], vec![]);
        d.set_lighting(&light(Effect::Static, 100)).unwrap();
        let c = [0x11, 0x22, 0x33];
        let colors = [c, c, c, c].concat();
        // Bomba: ámbito 2 (los dos anillos), modo 3, brillo 4, velocidad 2, 4 colores, dirección, apagado, fuente.
        let pump = packet(&[&[0x01, 0x83, 0, 0, 0, 0x13, 2, 3, 4, 2], &colors[..], &[0, 0, 0]].concat());
        // Ventiladores: modo 3, brillo 4, velocidad 2, 4 colores, dirección, apagado, fuente, sin copiar la bomba, 24 LED.
        let fan = packet(&[&[0x01, 0x85, 0, 0, 0, 0x14, 3, 4, 2], &colors[..], &[0, 0, 0, 0, 24]].concat());
        assert_eq!(written(&f), vec![pump, fan]);
        assert!(f.handle().lock().unwrap().features_sent.is_empty());
    }

    #[test]
    fn modes_and_brightness_steps() {
        let (mut d, f) = with_replies(vec![], vec![]);
        for (e, b) in [(Effect::Breathing, 50), (Effect::ColorCycle, 75), (Effect::Static, 1), (Effect::Static, 0)] {
            d.set_lighting(&light(e, b)).unwrap();
        }
        let got: Vec<(u8, u8)> = written(&f).iter().step_by(2).map(|p| (p[7], p[8])).collect();
        assert_eq!(got, vec![(4, 2), (2, 3), (3, 1), (3, 0)]);
        let fans: Vec<(u8, u8)> = written(&f).iter().skip(1).step_by(2).map(|p| (p[6], p[7])).collect();
        assert_eq!(fans, got);
    }

    #[test]
    fn off_is_black_with_zero_brightness() {
        let (mut d, f) = with_replies(vec![], vec![]);
        d.set_lighting(&light(Effect::Off, 100)).unwrap();
        let w = written(&f);
        assert_eq!(w[0], packet(&[0x01, 0x83, 0, 0, 0, 0x13, 2, 3, 0, 2]));
        let mut fan = packet(&[0x01, 0x85, 0, 0, 0, 0x14, 3, 0, 2]);
        fan[25] = 24;
        assert_eq!(w[1], fan);
    }

    #[test]
    fn sensors_read_fan_and_pump_rpm() {
        let (mut d, f) = with_replies(vec![reply(1200, 2910)], vec![]);
        // Una respuesta vieja en la cola no debe confundirse con la nueva.
        f.handle().lock().unwrap().responses.push_back(reply(1, 1));
        let s = d.sensors();
        assert_eq!(written(&f), vec![packet(&[0x01, 0x81])]);
        let got: Vec<_> = s.iter().map(|s| (s.label.as_str(), s.kind, s.value)).collect();
        assert_eq!(got, vec![("Bomba", SensorKind::Rpm, Some(2910.0)), ("Ventiladores", SensorKind::Rpm, Some(1200.0))]);
    }

    #[test]
    fn ignores_other_replies_and_survives_silence() {
        let other = packet(&[0x01, 0x83, 0, 0, 0, 4, 9, 9, 9, 9]);
        let (mut d, _) = with_replies(vec![other, reply(800, 2500)], vec![]);
        assert_eq!(d.sensors()[0].value, Some(2500.0));
        let (mut d, _) = with_replies(vec![], vec![]);
        assert_eq!(d.sensors().iter().map(|s| s.value).collect::<Vec<_>>(), vec![None, None]);
        let (mut d, _) = with_replies(vec![vec![0x01, 0x81, 0, 0, 0, 4, 1]], vec![]);
        assert_eq!(d.sensors()[0].value, None, "respuesta corta");
    }

    fn mode(m: &str) -> SettingValue {
        SettingValue::Choice(m.into())
    }

    fn speeds(f: &FakeTransport) -> Vec<Vec<u8>> {
        written(f).into_iter().filter(|p| matches!(p[1], 0x8A | 0x8B)).collect()
    }

    #[test]
    fn cooling_modes_send_exact_packets() {
        for (m, pump, fan) in [("Silencioso", 60, 40), ("Normal", 75, 55), ("Máximo", 100, 100)] {
            let (mut d, f) = with_replies(vec![], vec![]);
            assert_eq!(d.settings()[0].value, mode(""), "no se sabe a qué velocidad estaba");
            d.apply_setting(COOLING, &mode(m)).unwrap();
            assert_eq!(written(&f), vec![packet(&[0x01, 0x8A, 0, 0, 0, 2, 0, pump]), packet(&[0x01, 0x8B, 0, 0, 0, 2, 0, fan])], "{m}");
            assert_eq!(d.settings()[0].value, mode(m));
        }
    }

    #[test]
    fn speed_never_goes_below_the_floor() {
        for v in 0..=255 {
            let [p, f] = speed_packets(v, v);
            assert!((60..=100).contains(&p[7]) && (40..=100).contains(&f[7]), "{v}");
        }
    }

    #[test]
    fn unknown_modes_send_nothing() {
        let (mut d, f) = with_replies(vec![], vec![]);
        for (k, v) in [(COOLING, mode("Apagada")), (COOLING, mode("")), (COOLING, SettingValue::Int(0)), ("otro", mode("Normal"))] {
            assert_eq!(d.apply_setting(k, &v), Err(DeviceError::Unsupported));
        }
        assert!(written(&f).is_empty());
    }

    #[test]
    fn speed_waits_for_l_connect_to_close() {
        let (mut d, f) = with_replies(vec![], vec!["L-Connect-Service.exe"]);
        assert_eq!(d.apply_setting(COOLING, &mode("Normal")), Err(DeviceError::OfficialAppRunning("L-Connect 3")));
        assert!(written(&f).is_empty());
        assert_eq!(d.settings()[0].value, mode(""));
    }

    #[test]
    fn a_pump_that_does_not_turn_gets_full_speed() {
        let (mut d, f) = with_replies(vec![reply(900, 300)], vec![]);
        for _ in 0..20 {
            d.sensors();
        }
        assert!(speeds(&f).is_empty(), "sin haber elegido un modo no se toca");
        d.apply_setting(COOLING, &mode("Silencioso")).unwrap();
        for _ in 0..PATIENCE - 1 {
            d.sensors();
        }
        assert_eq!(speeds(&f).len(), 2, "un momento para que cambie de vueltas");
        d.sensors();
        let s = speeds(&f);
        assert_eq!((s.len(), s[2][7], s[3][7]), (4, 100, 100));
        assert_eq!(d.settings()[0].value, mode("Máximo"));
    }

    #[test]
    fn a_healthy_pump_keeps_the_chosen_mode() {
        let (mut d, f) = with_replies(vec![reply(900, 2600)], vec![]);
        d.apply_setting(COOLING, &mode("Silencioso")).unwrap();
        for _ in 0..30 {
            d.sensors();
        }
        assert_eq!(speeds(&f).len(), 2);
    }

    fn auto_with(replies: Vec<Vec<u8>>, temp: Arc<Mutex<Option<f32>>>) -> (LianLiGalahad2, FakeTransport) {
        let (d, f) = with_replies(replies, vec![]);
        (d.with_temperature(Box::new(move || *temp.lock().unwrap())), f)
    }

    fn sent(f: &FakeTransport) -> Vec<(u8, u8)> {
        speeds(f).chunks(2).map(|p| (p[0][7], p[1][7])).collect()
    }

    #[test]
    fn pump_and_fans_can_have_their_own_colour() {
        let (a, b) = (Lighting { effect: Effect::Static, color: Rgb::new(255, 0, 0), brightness: 100 }, Lighting { effect: Effect::Static, color: Rgb::new(0, 0, 255), brightness: 50 });
        let f = FakeTransport::default();
        let mut d = LianLiGalahad2::new(Box::new(f.clone()), Box::new(Procs(Default::default())));
        d.set_zones(&[a, b]).unwrap();
        assert_eq!(f.handle().lock().unwrap().written, [light_packets(&a)[0].to_vec(), light_packets(&b)[1].to_vec()]);
        assert_eq!(d.set_zones(&[a]), Err(DeviceError::Unsupported));
    }

    #[test]
    fn automatic_is_quiet_at_once_with_a_cool_processor_and_follows_it() {
        let temp = Arc::new(Mutex::new(Some(30.0)));
        let (mut d, f) = auto_with(vec![reply(900, 2600)], temp.clone());
        d.apply_setting(COOLING, &mode(AUTO)).unwrap();
        assert_eq!(sent(&f), [(60, 40)]);
        assert_eq!(d.settings()[0].value, mode(AUTO));
        let at = Instant::now();
        for s in 1..=70 {
            d.follow(at + Duration::from_secs(s));
        }
        assert_eq!(sent(&f).len(), 1, "nada que cambiar");
        *temp.lock().unwrap() = Some(90.0);
        for s in 71..=110 {
            d.follow(at + Duration::from_secs(s));
        }
        assert_eq!(sent(&f).last(), Some(&(100, 100)));
        assert_eq!(d.settings()[0].value, mode(AUTO));
        assert_eq!(d.sensors().iter().find(|s| s.label == POWER).and_then(|s| s.value), Some(100.0));
    }

    #[test]
    fn choosing_it_again_does_not_start_over() {
        let (mut d, f) = auto_with(vec![], Arc::new(Mutex::new(Some(30.0))));
        for _ in 0..3 {
            d.apply_setting(COOLING, &mode(AUTO)).unwrap();
        }
        assert_eq!(sent(&f).len(), 1);
    }

    #[test]
    fn the_custom_curve_moves_pump_and_fans_apart() {
        let (mut d, f) = auto_with(vec![reply(900, 2600)], Arc::new(Mutex::new(Some(50.0))));
        assert!(CURVE < COOLING, "al poner un perfil la curva llega antes que el modo");
        d.apply_setting(CURVE, &mode("60,60,70,80,90,100;40,40,85,90,95,100")).unwrap();
        assert!(sent(&f).is_empty(), "guardar la curva no cambia nada si no se usa");
        d.apply_setting(COOLING, &mode(CUSTOM)).unwrap();
        assert_eq!(sent(&f), [(70, 85)]);
        assert_eq!(d.settings()[0].value, mode(CUSTOM));
        d.apply_setting(CURVE, &mode("60,60,60,80,90,100;40,40,45,90,95,100")).unwrap();
        d.sensors();
        assert_eq!(sent(&f), [(70, 85), (60, 45)]);
        assert_eq!(d.apply_setting(CURVE, &mode("rota")), Err(DeviceError::Unsupported));
        let s = d.sensors();
        assert_eq!(s.iter().find(|s| s.label == FAN_POWER).and_then(|s| s.value), Some(45.0));
    }

    #[test]
    fn a_stuck_pump_wins_over_the_curve() {
        let (mut d, f) = auto_with(vec![reply(900, 300)], Arc::new(Mutex::new(Some(40.0))));
        d.apply_setting(COOLING, &mode(CUSTOM)).unwrap();
        for _ in 0..PATIENCE {
            d.sensors();
        }
        assert_eq!(sent(&f).last(), Some(&(100, 100)));
        assert_eq!(d.settings()[0].value, mode("Máximo"));
    }

    #[test]
    fn handing_over_leaves_the_speed_alone() {
        let (mut d, f) = auto_with(vec![], Arc::new(Mutex::new(Some(30.0))));
        d.apply_setting(COOLING, &mode(AUTO)).unwrap();
        d.hand_over();
        assert_eq!(sent(&f), [(60, 40)]);
    }

    #[test]
    fn choosing_a_fixed_mode_ends_the_automatic_one() {
        let (mut d, f) = auto_with(vec![], Arc::new(Mutex::new(Some(90.0))));
        d.apply_setting(COOLING, &mode(AUTO)).unwrap();
        d.apply_setting(COOLING, &mode("Silencioso")).unwrap();
        let n = speeds(&f).len();
        for s in 1..=60 {
            d.follow(Instant::now() + Duration::from_secs(s));
        }
        assert_eq!(speeds(&f).len(), n);
    }

    #[test]
    fn a_stuck_pump_wins_over_the_automatic_mode() {
        let (mut d, _) = auto_with(vec![reply(900, 300)], Arc::new(Mutex::new(Some(40.0))));
        d.apply_setting(COOLING, &mode(AUTO)).unwrap();
        for _ in 0..PATIENCE {
            d.sensors();
        }
        assert_eq!(d.settings()[0].value, mode("Máximo"));
    }

    #[test]
    fn closing_nexo_does_not_leave_it_quiet() {
        let (mut d, f) = auto_with(vec![], Arc::new(Mutex::new(Some(40.0))));
        d.apply_setting(COOLING, &mode(AUTO)).unwrap();
        assert_eq!(speeds(&f).last().unwrap()[7], 40);
        drop(d);
        assert_eq!(speeds(&f).iter().rev().take(2).map(|p| p[7]).collect::<Vec<_>>(), [55, 75]);
        // Elegido a mano, se respeta.
        let (mut d, f) = with_replies(vec![], vec![]);
        d.apply_setting(COOLING, &mode("Silencioso")).unwrap();
        drop(d);
        assert_eq!(speeds(&f).len(), 2);
    }

    #[test]
    fn automatic_waits_while_l_connect_is_open_and_then_sends_again() {
        let procs = Arc::new(Mutex::new(vec![]));
        let f = FakeTransport::default();
        let mut d = LianLiGalahad2::new(Box::new(f.clone()), Box::new(Procs(procs.clone()))).with_temperature(Box::new(|| Some(60.0)));
        d.apply_setting(COOLING, &mode(AUTO)).unwrap();
        procs.lock().unwrap().push("L-Connect 3.exe");
        d.sensors();
        assert_eq!(speeds(&f).len(), 2);
        procs.lock().unwrap().clear();
        d.sensors();
        assert_eq!(speeds(&f).len(), 4, "L-Connect la habrá dejado a su manera");
    }

    /// Ni las luces ni leer las revoluciones cambian la velocidad de la bomba (0x8A) o los ventiladores (0x8B).
    #[test]
    fn lights_and_sensors_never_change_the_speed() {
        let (mut d, f) = with_replies(vec![reply(1, 2)], vec![]);
        for e in d.lighting_effects() {
            d.set_lighting(&light(*e, 60)).unwrap();
        }
        d.sensors();
        let w = written(&f);
        assert_eq!(w.len(), 9);
        assert!(w.iter().all(|p| matches!(p[1], 0x81 | 0x83 | 0x85)));
    }

    #[test]
    fn blocked_while_l_connect_or_its_service_runs() {
        for app in ["L-Connect 3.exe", "L-Connect-Service.exe"] {
            let (mut d, f) = with_replies(vec![reply(1, 2)], vec![app]);
            assert_eq!(d.status(), DeviceStatus::Blocked("L-Connect 3"));
            assert_eq!(d.set_lighting(&light(Effect::Static, 100)), Err(DeviceError::OfficialAppRunning("L-Connect 3")));
            assert_eq!(d.sensors().iter().map(|s| s.value).collect::<Vec<_>>(), vec![None, None]);
            assert!(written(&f).is_empty(), "no se envía nada, tampoco preguntas");
        }
    }

    #[test]
    fn unblocks_when_the_app_closes() {
        let procs = Arc::new(Mutex::new(vec!["L-Connect 3.exe"]));
        let mut d = LianLiGalahad2::new(Box::new(FakeTransport::default()), Box::new(Procs(procs.clone())));
        assert_eq!(d.status(), DeviceStatus::Blocked("L-Connect 3"));
        procs.lock().unwrap().clear();
        d.sensors();
        assert_eq!(d.status(), DeviceStatus::Ok);
    }

    #[test]
    fn write_error_marks_disconnected() {
        let (mut d, f) = with_replies(vec![], vec![]);
        f.handle().lock().unwrap().fail_writes = true;
        assert!(d.set_lighting(&light(Effect::Static, 100)).is_err());
        assert_eq!(d.status(), DeviceStatus::Disconnected);
    }

    #[test]
    fn picks_the_control_interface() {
        let info = |pid, usage_page, usage, interface| HidInfo { vid: 0x0416, pid, usage_page, usage, interface, path: String::new() };
        let all = [info(0x7373, 0xFF1C, 0x92, 1), info(0x7373, 0xFF1B, 0x91, 2)];
        assert_eq!(find(&all).map(|i| i.interface), Some(2));
        assert_eq!(find(&all[..1]), None);
        assert_eq!(find(&[info(0x7371, 0xFF1B, 0x91, 2)]), None, "solo el modelo comprobado");
    }
}
