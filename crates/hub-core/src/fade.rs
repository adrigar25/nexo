//! Cambio suave: al elegir otra luz, cada aparato va de la que tenía a la nueva poco a poco.

use crate::{DeviceId, Effect, Lighting, Rgb};
use std::collections::BTreeMap;

pub const MAX_MS: u32 = 3000;

/// Color que se ve de verdad, con el brillo ya aplicado (0–255).
type Seen = [f32; 3];

fn seen(l: &Lighting) -> Seen {
    let k = if l.effect == Effect::Off { 0.0 } else { l.brightness.min(100) as f32 / 100.0 };
    [l.color.r, l.color.g, l.color.b].map(|v| v as f32 * k)
}

#[derive(Debug, Default)]
pub struct Fader {
    shown: BTreeMap<DeviceId, Seen>,
    /// De dónde sale y en qué segundo empezó.
    from: BTreeMap<DeviceId, (Seen, f64)>,
}

impl Fader {
    /// Apunta lo que se le ha mandado a un aparato.
    pub fn sent(&mut self, id: &DeviceId, l: &Lighting) {
        self.shown.insert(id.clone(), seen(l));
    }

    /// Empieza un cambio desde lo que se ve ahora. `false` si no se sabe qué se ve: se cambia de golpe.
    pub fn begin(&mut self, id: &DeviceId, now: f64) -> bool {
        let Some(s) = self.shown.get(id) else { return false };
        self.from.insert(id.clone(), (*s, now));
        true
    }

    pub fn fading(&self, id: &DeviceId) -> bool {
        self.from.contains_key(id)
    }

    pub fn active(&self) -> bool {
        !self.from.is_empty()
    }

    pub fn keep(&mut self, f: impl Fn(&DeviceId) -> bool) {
        self.from.retain(|id, _| f(id));
    }

    /// Lo que toca mandar ahora camino de `to`. Al llegar es exactamente `to`.
    pub fn step(&mut self, id: &DeviceId, to: Lighting, now: f64, ms: u32) -> Lighting {
        let Some((from, start)) = self.from.get(id).copied() else { return to };
        let x = if ms == 0 { 1.0 } else { ((now - start) * 1000.0 / ms as f64).clamp(0.0, 1.0) as f32 };
        if x >= 1.0 {
            self.from.remove(id);
            return to;
        }
        // Arranca deprisa y frena al llegar: al arrastrar una barra responde enseguida.
        let k = 1.0 - (1.0 - x) * (1.0 - x);
        let end = seen(&to);
        let c: Seen = std::array::from_fn(|i| from[i] + (end[i] - from[i]) * k);
        // El brillo va de diez en diez, que es lo que entiende la placa, y el color afina.
        let need = c.iter().fold(0.0f32, |a, b| a.max(*b)) / 255.0 * 100.0;
        let own = if to.effect == Effect::Off { 0 } else { to.brightness.min(100) };
        let brightness = if need <= own as f32 { own } else { ((need / 10.0).ceil() * 10.0).min(100.0) as u8 }.max(1);
        let [r, g, b] = c.map(|v| (v * 100.0 / brightness as f32).round().min(255.0) as u8);
        Lighting { effect: Effect::Static, color: Rgb::new(r, g, b), brightness }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(r: u8, g: u8, b: u8, brightness: u8) -> Lighting {
        Lighting { effect: Effect::Static, color: Rgb::new(r, g, b), brightness }
    }

    #[test]
    fn goes_little_by_little_and_ends_exactly_there() {
        for (a, b) in [(l(255, 0, 0, 100), l(0, 0, 255, 60)), (l(255, 255, 255, 30), l(10, 200, 30, 100)), (l(200, 90, 0, 80), Lighting { effect: Effect::Off, ..l(200, 90, 0, 80) })] {
            let (mut f, id) = (Fader::default(), DeviceId("x".into()));
            assert!(!f.begin(&id, 0.0), "sin saber qué se ve, de golpe");
            f.sent(&id, &a);
            assert!(f.begin(&id, 10.0));
            let mut prev = seen(&a);
            for i in 0..60 {
                let s = f.step(&id, b, 10.0 + i as f64 / 60.0, 1000);
                let now = seen(&s);
                for k in 0..3 {
                    assert!((now[k] - prev[k]).abs() <= 11.0, "salto en {i}: {prev:?} → {now:?}");
                }
                prev = now;
            }
            assert!(f.active());
            assert_eq!(f.step(&id, b, 11.0, 1000), b);
            assert!(!f.active());
        }
    }

    #[test]
    fn a_new_change_halfway_starts_from_what_is_seen() {
        let (mut f, id) = (Fader::default(), DeviceId("x".into()));
        f.sent(&id, &l(200, 0, 0, 100));
        f.begin(&id, 0.0);
        let mid = f.step(&id, l(0, 0, 200, 100), 0.4, 1000);
        f.sent(&id, &mid);
        f.begin(&id, 0.4);
        let s = seen(&f.step(&id, l(0, 200, 0, 100), 0.4, 1000));
        assert!(s.iter().zip(seen(&mid)).all(|(a, b)| (a - b).abs() < 2.0));
    }

    #[test]
    fn zero_is_instant() {
        let (mut f, id) = (Fader::default(), DeviceId("x".into()));
        f.sent(&id, &l(1, 2, 3, 100));
        f.begin(&id, 0.0);
        assert_eq!(f.step(&id, l(9, 9, 9, 50), 0.0, 0), l(9, 9, 9, 50));
    }
}
