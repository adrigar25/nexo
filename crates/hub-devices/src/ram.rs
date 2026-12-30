//! Luces de la RAM (G.Skill Trident Z RGB) a través del ayudante `nexo-ram.exe`.
//!
//! Escribir en los módulos tarda unos 9 ms, así que lo hace un hilo aparte: solo le importa el
//! último color pedido y nunca frena a los demás aparatos.

use crate::apps::MSI_CENTER;
use hub_core::{Device, DeviceError, DeviceId, DeviceStatus, Effect, Lighting, OfficialApp, Rgb, Setting, SettingOptions, SettingValue};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

pub const HELPER: &str = r"C:\Program Files\Nexo\nexo-ram.exe";
const PIPE: &str = r"\\.\pipe\nexo-ram";
/// Como mucho 30 cambios por segundo: el bus de la memoria lo usan también los sensores.
const EVERY: Duration = Duration::from_millis(33);
const RETRY: Duration = Duration::from_secs(1);
/// Blanco de fábrica: el que el usuario ajustó a ojo en su equipo.
const WHITE_DEFAULT: Rgb = Rgb::new(113, 212, 255);
/// Al encender el PC, el ayudante puede arrancar después que el agente: se le espera este rato.
const PATIENCE: Duration = Duration::from_secs(40);
/// Cuántos `RamLights` se han creado: uno viejo no debe pisar el color de uno nuevo.
static NEWEST: AtomicU64 = AtomicU64::new(0);

/// Manda un mensaje y devuelve la respuesta; `None` si no hay nadie.
pub trait Link: Send {
    fn ask(&mut self, msg: [u8; 4]) -> Option<u8>;
}

#[derive(Default)]
struct PipeLink(Option<std::fs::File>);

impl Link for PipeLink {
    fn ask(&mut self, msg: [u8; 4]) -> Option<u8> {
        use std::io::{Read, Write};
        use std::os::windows::fs::OpenOptionsExt;
        if self.0.is_none() {
            // SECURITY_IDENTIFICATION: quien escuche no puede hacerse pasar por el usuario.
            self.0 = std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(0x10000).open(PIPE).ok();
        }
        let f = self.0.as_mut()?;
        let mut answer = [0u8];
        if f.write_all(&msg).and_then(|_| f.read_exact(&mut answer)).is_err() {
            self.0 = None;
            return None;
        }
        Some(answer[0])
    }
}

struct DryLink;

impl Link for DryLink {
    fn ask(&mut self, msg: [u8; 4]) -> Option<u8> {
        use std::io::Write;
        let log = crate::transport::dryrun_log_path();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
            let _ = writeln!(f, "{}", crate::dryrun::hex_line("ram", "color", &msg));
        }
        Some(0)
    }
}

struct State {
    want: Option<[u8; 3]>,
    status: DeviceStatus,
    stop: bool,
}

pub struct RamLights {
    /// Blanco elegido (corrección de color); 255 en todo = sin tocar.
    white: Rgb,
    /// Última luz pedida, para reenviarla al cambiar la corrección.
    last: Option<Lighting>,
    shared: Arc<(Mutex<State>, Condvar)>,
}

impl RamLights {
    pub fn new(link: Box<dyn Link>) -> RamLights {
        RamLights::counted(link, &NEWEST)
    }

    fn counted(link: Box<dyn Link>, newest: &'static AtomicU64) -> RamLights {
        let shared = Arc::new((Mutex::new(State { want: None, status: DeviceStatus::Ok, stop: false }), Condvar::new()));
        let s = shared.clone();
        let turn = newest.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = std::thread::Builder::new().name("luces de la RAM".into()).spawn(move || run(link, &s, newest, turn));
        RamLights { white: WHITE_DEFAULT, last: None, shared }
    }
}

fn run(mut link: Box<dyn Link>, shared: &(Mutex<State>, Condvar), newest: &AtomicU64, turn: u64) {
    let (lock, bell) = shared;
    let mut sent: Option<[u8; 3]> = None;
    let mut seen = SystemTime::now();
    let mut stopped: Option<Instant> = None;
    loop {
        let mut g = lock.lock().unwrap();
        if g.want == sent && !g.stop {
            g = bell.wait_timeout(g, RETRY).unwrap().0;
        }
        // Un salto en el reloj es que el PC ha estado suspendido: los módulos olvidan el color.
        if seen.elapsed().is_ok_and(|d| d > Duration::from_secs(15)) {
            sent = None;
        }
        seen = SystemTime::now();
        let (want, stop) = (g.want, g.stop);
        drop(g);
        if stop {
            let since = *stopped.get_or_insert_with(Instant::now);
            if want == sent || since.elapsed() > PATIENCE || newest.load(Ordering::SeqCst) != turn {
                return;
            }
        }
        let msg = match want {
            Some([r, g, b]) if want != sent => [b'C', r, g, b],
            _ => *b"P\0\0\0",
        };
        let status = match link.ask(msg) {
            Some(0) => {
                if msg[0] == b'C' {
                    sent = want;
                }
                DeviceStatus::Ok
            }
            Some(1) => {
                sent = None; // Al cerrarse la otra app hay que volver a mandarlo.
                DeviceStatus::Blocked(MSI_CENTER.name)
            }
            _ => {
                sent = None;
                DeviceStatus::Disconnected
            }
        };
        lock.lock().unwrap().status = status;
        std::thread::sleep(if status == DeviceStatus::Ok { EVERY } else { RETRY });
    }
}

impl Drop for RamLights {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap().stop = true;
        self.shared.1.notify_all();
    }
}

impl Device for RamLights {
    fn id(&self) -> DeviceId {
        DeviceId("ram".into())
    }
    fn name(&self) -> String {
        "Memoria RAM".into()
    }
    fn status(&self) -> DeviceStatus {
        self.shared.0.lock().unwrap().status
    }
    fn lighting_effects(&self) -> &'static [Effect] {
        &[Effect::Static, Effect::Off]
    }
    fn fast_lighting(&self) -> bool {
        true
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        Some(&MSI_CENTER)
    }
    fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
        self.last = Some(*l);
        let l = l.clamped();
        let k = crate::msi::corrected(l.color, self.white);
        let scale = |v: u8| (v as u16 * l.brightness as u16 / 100) as u8;
        let c = if l.effect == Effect::Off { [0; 3] } else { [scale(k.r), scale(k.g), scale(k.b)] };
        self.shared.0.lock().unwrap().want = Some(c);
        self.shared.1.notify_all();
        Ok(())
    }
    fn settings(&mut self) -> Vec<Setting> {
        white_settings(self.white)
    }
    fn apply_setting(&mut self, key: &str, v: &SettingValue) -> Result<(), DeviceError> {
        set_white(&mut self.white, key, v)?;
        match self.last {
            Some(l) => self.set_lighting(&l),
            None => Ok(()),
        }
    }
}

/// Las tres barras del corrector de blanco.
pub(crate) fn white_settings(white: Rgb) -> Vec<Setting> {
    [("r", "rojo", white.r), ("g", "verde", white.g), ("b", "azul", white.b)]
        .into_iter()
        .map(|(ch, what, v)| {
            Setting {
                key: format!("white_{ch}"),
                label: format!("Blanco · {what}"),
                value: SettingValue::Int(v as i64),
                options: SettingOptions::Range { min: 0, max: 255, step: 1 },
            }
        })
        .collect()
}

pub(crate) fn set_white(white: &mut Rgb, key: &str, v: &SettingValue) -> Result<(), DeviceError> {
    let SettingValue::Int(n) = v else { return Err(DeviceError::Unsupported) };
    let n = (*n).clamp(0, 255) as u8;
    match key {
        "white_r" => white.r = n,
        "white_g" => white.g = n,
        "white_b" => white.b = n,
        _ => return Err(DeviceError::Unsupported),
    }
    Ok(())
}

/// Solo si el ayudante está instalado. En seco se enseña igualmente, sin mandar nada.
pub fn detect_ram(dry_run: bool) -> Option<RamLights> {
    if dry_run {
        return Some(RamLights::new(Box::new(DryLink)));
    }
    std::path::Path::new(HELPER).exists().then(|| RamLights::new(Box::new(PipeLink::default())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<(Vec<[u8; 4]>, Option<u8>)>>);
    impl Link for Fake {
        fn ask(&mut self, msg: [u8; 4]) -> Option<u8> {
            let mut g = self.0.lock().unwrap();
            if msg[0] == b'C' && g.1.is_some() {
                g.0.push(msg);
            }
            g.1
        }
    }
    fn lights(answer: Option<u8>) -> (RamLights, Fake) {
        let f = Fake::default();
        f.0.lock().unwrap().1 = answer;
        (RamLights::counted(Box::new(f.clone()), Box::leak(Box::default())), f)
    }
    fn fixed(r: u8, g: u8, b: u8, brightness: u8) -> Lighting {
        Lighting { effect: Effect::Static, color: Rgb::new(r, g, b), brightness }
    }
    fn wait(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    #[test]
    fn sends_the_colour_with_its_brightness_and_only_once() {
        let (mut d, f) = lights(Some(0));
        for _ in 0..5 {
            d.set_lighting(&fixed(200, 100, 0, 50)).unwrap();
            wait(40);
        }
        assert_eq!(f.0.lock().unwrap().0, [[b'C', 100, 50, 0]]);
        d.set_lighting(&Lighting { effect: Effect::Off, ..fixed(200, 100, 0, 50) }).unwrap();
        wait(80);
        assert_eq!(f.0.lock().unwrap().0.last(), Some(&[b'C', 0, 0, 0]));
        assert_eq!(d.status(), DeviceStatus::Ok);
    }

    #[test]
    fn the_white_can_be_corrected_with_three_bars() {
        let (mut d, f) = lights(Some(0));
        let keys: Vec<String> = d.settings().iter().map(|s| s.key.clone()).collect();
        assert_eq!(keys, ["white_r", "white_g", "white_b"]);
        let v: Vec<SettingValue> = d.settings().into_iter().map(|s| s.value).collect();
        assert_eq!(v, [113, 212, 255].map(SettingValue::Int), "de fábrica, lo que ajustó el usuario");
        d.set_lighting(&fixed(255, 255, 255, 100)).unwrap();
        wait(80);
        d.apply_setting("white_g", &SettingValue::Int(155)).unwrap();
        wait(80);
        assert_eq!(f.0.lock().unwrap().0, [[b'C', 113, 212, 255], [b'C', 113, 155, 255]], "se ve al mover la barra");
        d.set_lighting(&fixed(255, 255, 255, 50)).unwrap();
        wait(80);
        assert_eq!(f.0.lock().unwrap().0.last(), Some(&[b'C', 56, 77, 127]), "también con menos brillo");
        d.set_lighting(&fixed(0, 200, 0, 100)).unwrap();
        wait(80);
        assert_eq!(f.0.lock().unwrap().0.last(), Some(&[b'C', 0, 200, 0]), "los colores puros no cambian");
        assert!(d.apply_setting("otra", &SettingValue::Int(1)).is_err());
    }

    #[test]
    fn an_animation_never_floods_the_memory_bus() {
        let (mut d, f) = lights(Some(0));
        for i in 0..100u8 {
            d.set_lighting(&fixed(i, 0, 0, 100)).unwrap();
            wait(3);
        }
        wait(80);
        let sent = f.0.lock().unwrap().0.clone();
        assert!(sent.len() <= 16, "{} mensajes", sent.len());
        assert_eq!(sent.last(), Some(&[b'C', 99, 0, 0]), "el último color llega siempre");
    }

    #[test]
    fn retries_when_mystic_light_closes() {
        let (mut d, f) = lights(Some(1));
        d.set_lighting(&fixed(0, 2, 3, 100)).unwrap();
        wait(100);
        assert_eq!(d.status(), DeviceStatus::Blocked("MSI Center"));
        f.0.lock().unwrap().1 = Some(0);
        wait(2300);
        assert_eq!(d.status(), DeviceStatus::Ok);
        assert_eq!(f.0.lock().unwrap().0.last(), Some(&[b'C', 0, 2, 3]));
    }

    #[test]
    fn the_colour_still_arrives_if_the_helper_starts_later() {
        // Al encender el PC, el agente aplica el perfil y suelta el aparato antes de que haya ayudante.
        let (mut d, f) = lights(None);
        d.set_lighting(&fixed(0, 8, 9, 100)).unwrap();
        wait(50);
        drop(d);
        wait(1200);
        f.0.lock().unwrap().1 = Some(0);
        wait(1300);
        assert_eq!(f.0.lock().unwrap().0.last(), Some(&[b'C', 0, 8, 9]));
        let n = f.0.lock().unwrap().0.len();
        wait(1300);
        assert_eq!(f.0.lock().unwrap().0.len(), n, "y luego para");
    }

    #[test]
    fn says_so_when_the_helper_is_not_there() {
        let (d, _) = lights(None);
        wait(1300);
        assert_eq!(d.status(), DeviceStatus::Disconnected);
    }
}
