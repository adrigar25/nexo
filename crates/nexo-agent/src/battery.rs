//! Batería del ratón y de los cascos para los iconos junto al reloj.

use hub_core::battery::{Batteries, Charge};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Más viejo que esto, lo que dejó Nexo no vale: está cerrado.
const FRESH: Duration = Duration::from_secs(90);
/// Cada cuánto se pregunta a los aparatos con Nexo cerrado.
const ASK_EVERY: Duration = Duration::from_secs(20);

/// Lo que hay que enseñar; `None` si la opción está quitada.
static NOW: Mutex<Option<Batteries>> = Mutex::new(None);

pub fn now() -> Option<Batteries> {
    *NOW.lock().unwrap()
}

/// Hilo que mantiene `now()` al día.
pub fn watch(dry_run: bool) {
    std::thread::spawn(move || {
        let dir = hub_devices::transport::data_dir();
        let mut asked: Option<Instant> = None;
        loop {
            let next = if !hub_core::AppConfig::load(&dir).tray_battery {
                asked = None;
                Some(None)
            } else if let Some(b) = Batteries::load_fresh(&dir, FRESH) {
                asked = None;
                Some(Some(b))
            } else if asked.is_none_or(|t| t.elapsed() >= ASK_EVERY) {
                asked = Some(Instant::now());
                Some(Some(ask(dry_run).or_known(now().unwrap_or_default())))
            } else {
                None
            };
            if let Some(v) = next {
                *NOW.lock().unwrap() = v;
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

/// Pregunta a los aparatos. Solo lee.
fn ask(dry_run: bool) -> Batteries {
    let mut devices = {
        let _g = hub_devices::lock::hardware();
        let mut d = hub_devices::logitech::detect_logitech(&hub_devices::transport::enumerate_hid(), dry_run);
        d.iter_mut().for_each(|d| {
            d.sensors();
        });
        d
    };
    // Los cascos contestan un poco después de preguntarles.
    std::thread::sleep(Duration::from_millis(500));
    let _g = hub_devices::lock::hardware();
    let mut out = Batteries::default();
    for d in devices.iter_mut() {
        let v = Charge::from_sensors(&d.sensors());
        match d.id().as_str() {
            "logi-mouse" => out.mouse = v,
            "logi-headset" => out.headset = v,
            _ => {}
        }
    }
    out
}
