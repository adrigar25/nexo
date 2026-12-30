//! Temperatura del procesador, a través del ayudante `nexo-cpu.exe` (leerla pide administrador).
//!
//! La pregunta va en un hilo aparte: si el ayudante se atasca, los demás aparatos siguen.

use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

const PIPE: &str = r"\\.\pipe\nexo-cpu";
const EVERY: Duration = Duration::from_secs(1);
/// Una lectura más vieja que esto ya no dice cómo está el procesador.
const FRESH: Duration = Duration::from_secs(4);

static LAST: Mutex<Option<(f32, Instant)>> = Mutex::new(None);

/// Décimas de grado que manda el ayudante; `i16::MIN` = no lo sabe.
fn parse(b: [u8; 2]) -> Option<f32> {
    let t = i16::from_le_bytes(b) as f32 / 10.0;
    (1.0..=125.0).contains(&t).then_some(t)
}

fn fresh(last: Option<(f32, Instant)>, now: Instant) -> Option<f32> {
    last.filter(|(_, at)| now.saturating_duration_since(*at) < FRESH).map(|(t, _)| t)
}

fn ask(link: &mut Option<std::fs::File>) -> Option<f32> {
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    if link.is_none() {
        // SECURITY_IDENTIFICATION: quien escuche no puede hacerse pasar por el usuario.
        *link = std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(0x10000).open(PIPE).ok();
    }
    let f = link.as_mut()?;
    let mut b = [0u8; 2];
    if f.write_all(b"T").and_then(|_| f.read_exact(&mut b)).is_err() {
        *link = None;
        return None;
    }
    parse(b)
}

/// Última temperatura en °C; `None` si no está el ayudante o hace rato que no contesta.
pub fn read() -> Option<f32> {
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("temperatura del procesador".into()).spawn(|| {
            let mut link = None;
            loop {
                if let Some(t) = ask(&mut link) {
                    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((t, Instant::now()));
                }
                std::thread::sleep(EVERY);
            }
        });
    });
    fresh(*LAST.lock().unwrap_or_else(|e| e.into_inner()), Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_believable_temperatures_count() {
        assert_eq!(parse(473i16.to_le_bytes()), Some(47.3));
        for bad in [i16::MIN, 0, -100, 3000] {
            assert_eq!(parse(bad.to_le_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn an_old_reading_is_forgotten() {
        let t = Instant::now();
        assert_eq!(fresh(Some((50.0, t)), t + Duration::from_secs(2)), Some(50.0));
        assert_eq!(fresh(Some((50.0, t)), t + Duration::from_secs(5)), None);
        assert_eq!(fresh(None, t), None);
    }
}
