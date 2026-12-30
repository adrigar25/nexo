//! Encendido y apagado suaves del dibujo: la luz de cada pieza sube y baja poco a poco, sin saltos.

use crate::art::Lit;
use std::collections::BTreeMap;

/// Lo que tarda una pieza en encenderse o apagarse del todo.
pub const SECS: f64 = 1.4;
/// Tras un rato sin pintar, el reloj avanza como mucho esto: si no, el cambio se vería ya acabado.
const MAX_STEP: f64 = 0.05;

struct One {
    /// 0 = apagada, 1 = encendida del todo.
    k: f64,
    seen: f64,
    last: Lit,
}

#[derive(Default)]
pub struct Glow(BTreeMap<&'static str, One>);

impl Glow {
    /// Lo que hay que pintar ahora camino de `to`, y si aún se está moviendo.
    pub fn step(&mut self, key: &'static str, to: Lit, now: f64) -> (Lit, bool) {
        let one = self.0.entry(key).or_insert(One { k: 0.0, seen: now, last: Lit::OFF });
        let dt = (now - one.seen).clamp(0.0, MAX_STEP);
        one.seen = now;
        let goal = if to.color.is_some() { 1.0 } else { 0.0 };
        one.k = if one.k < goal { (one.k + dt / SECS).min(goal) } else { (one.k - dt / SECS).max(goal) };
        if to.color.is_some() {
            one.last = to;
        }
        if one.k == goal {
            return (to, false);
        }
        // Arranca y llega despacio, como una bombilla con regulador.
        let s = one.k * one.k * (3.0 - 2.0 * one.k);
        (Lit { a: one.last.a * s as f32, ..one.last }, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    const ON: Lit = Lit { color: Some(Color32::RED), a: 0.8 };

    fn run(g: &mut Glow, to: Lit, from: f64, secs: f64) -> Vec<(Lit, bool)> {
        (0..=(secs * 60.0) as usize).map(|i| g.step("teclado", to, from + i as f64 / 60.0)).collect()
    }

    #[test]
    fn turns_on_little_by_little_from_nothing() {
        let mut g = Glow::default();
        let v = run(&mut g, ON, 5.0, SECS + 0.1);
        assert!(v[0].0.a < 0.01, "empieza apagada");
        assert!(v.windows(2).all(|w| w[1].0.a >= w[0].0.a && w[1].0.a - w[0].0.a < 0.03), "sube sin saltos");
        assert!(v[42].0.a < 0.7 && v[42].1, "a medio camino sigue subiendo");
        let end = v.last().unwrap();
        assert_eq!((end.0.a, end.0.color, end.1), (ON.a, ON.color, false), "acaba en su luz exacta");
    }

    #[test]
    fn turns_off_keeping_its_colour_until_the_end() {
        let mut g = Glow::default();
        run(&mut g, ON, 0.0, SECS + 0.1);
        let v = run(&mut g, Lit::OFF, 2.0, SECS + 0.1);
        assert_eq!(v[30].0.color, ON.color);
        assert!(v.windows(2).all(|w| w[1].0.a <= w[0].0.a && w[0].0.a - w[1].0.a < 0.03));
        assert!(v.last().unwrap().0.color.is_none() && !v.last().unwrap().1);
    }

    #[test]
    fn a_long_pause_does_not_skip_the_fade() {
        let mut g = Glow::default();
        run(&mut g, Lit::OFF, 0.0, 0.1);
        assert!(g.step("teclado", ON, 60.0).0.a < 0.05);
    }

    #[test]
    fn once_on_it_follows_the_effect_as_is() {
        let mut g = Glow::default();
        run(&mut g, ON, 0.0, SECS + 0.1);
        let dim = Lit { a: 0.1, ..ON };
        assert_eq!(g.step("teclado", dim, 2.0).0.a, 0.1);
    }

    #[test]
    fn being_asked_twice_in_a_frame_changes_nothing() {
        let mut g = Glow::default();
        g.step("teclado", ON, 0.0);
        let a = g.step("teclado", ON, 0.04).0.a;
        assert_eq!(g.step("teclado", ON, 0.04).0.a, a);
    }
}
