//! Animaciones que lleva Nexo en vez del chip de cada aparato: así todos van a la vez.

use crate::{Effect, Lighting, Rgb};

/// Segundos que dura una respiración completa.
pub const BREATH_S: f32 = 4.0;
/// Segundos que tarda el arcoíris en dar la vuelta.
pub const CYCLE_S: f32 = 10.0;
pub const HEART_S: f32 = 2.2;
pub const CANDLE_S: f32 = 30.0;
pub const AURORA_S: f32 = 24.0;
pub const FIRE_S: f32 = 16.0;
pub const OCEAN_S: f32 = 18.0;
pub const SUNSET_S: f32 = 28.0;
pub const NEON_S: f32 = 9.0;
pub const CHASE_S: f32 = 4.2;
/// El arcoíris en cadena: seis colores, tres segundos cada uno.
pub const WAVE_S: f32 = 18.0;
/// Lo que tarda el destello del recorrido en encenderse y en apagarse.
const CHASE_UP: f32 = 0.16;
const CHASE_TAIL: f32 = 0.75;
/// Lo que tarda la luz en cruzar la barra de la gráfica. Lo lleva el chip: no cambia con la velocidad.
pub const SWEEP_S: f64 = 2.2;
/// Espera de la barra a que se apague la pieza anterior, y hueco normal entre dos piezas.
const SWEEP_LEAD: f64 = 0.45;
const SWEEP_GAP: f64 = 0.44;
pub const STARS_S: f32 = 20.0;
pub const STORM_S: f32 = 14.0;
pub const PARTY_S: f32 = 9.0;

const FIRE: [Rgb; 3] = [Rgb::new(0x8A, 0x10, 0x00), Rgb::new(0xFF, 0x48, 0x00), Rgb::new(0xFF, 0xA0, 0x20)];
const OCEAN: [Rgb; 4] = [Rgb::new(0x00, 0x28, 0xFF), Rgb::new(0x00, 0x90, 0xFF), Rgb::new(0x00, 0xFF, 0xC0), Rgb::new(0x00, 0x80, 0xFF)];
const SUNSET: [Rgb; 4] = [Rgb::new(0xFF, 0x60, 0x10), Rgb::new(0xFF, 0x18, 0x50), Rgb::new(0x90, 0x20, 0xFF), Rgb::new(0xFF, 0x18, 0x78)];
const NEON: [Rgb; 4] = [Rgb::new(0xFF, 0x00, 0xA0), Rgb::new(0x80, 0x00, 0xFF), Rgb::new(0x00, 0xE0, 0xFF), Rgb::new(0x80, 0x00, 0xFF)];
const WAVE: [Rgb; 6] = [Rgb::new(0xFF, 0x00, 0x00), Rgb::new(0xFF, 0x90, 0x00), Rgb::new(0x10, 0xFF, 0x00), Rgb::new(0x00, 0xD8, 0xFF), Rgb::new(0x10, 0x00, 0xFF), Rgb::new(0xFF, 0x00, 0xB0)];
const PARTY: [Rgb; 6] = [Rgb::new(0xFF, 0x00, 0x28), Rgb::new(0xFF, 0xB0, 0x00), Rgb::new(0x20, 0xFF, 0x30), Rgb::new(0x00, 0xD0, 0xFF), Rgb::new(0x40, 0x20, 0xFF), Rgb::new(0xFF, 0x00, 0xC0)];
const NIGHT: Rgb = Rgb::new(0x08, 0x18, 0x58);
const LIGHTNING: Rgb = Rgb::new(0xD8, 0xE4, 0xFF);
/// Cuándo brilla cada estrella y cuánto, en segundos del ciclo.
const GLINTS: [(f32, f32); 7] = [(1.4, 1.0), (4.0, 0.6), (6.1, 0.9), (9.2, 0.7), (11.8, 1.0), (14.9, 0.5), (18.0, 0.8)];
/// Relámpagos: pocos y con pausa, para que no moleste a la vista.
const BOLTS: [(f32, f32); 3] = [(3.0, 0.6), (3.5, 1.0), (10.0, 0.8)];

/// Entre qué niveles (en %) se mueve la respiración: cuánto se apaga y cuánto se enciende.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Breath {
    pub min: u8,
    pub max: u8,
}

impl Default for Breath {
    /// No baja del 12 %: por debajo, 8 bits por canal dan saltos que se ven.
    fn default() -> Self {
        Breath { min: 12, max: 100 }
    }
}

impl Breath {
    /// Valores con sentido: de 0 a 100 y con el mínimo por debajo del máximo.
    pub fn new(min: u8, max: u8) -> Breath {
        let max = max.min(100);
        Breath { min: min.min(max), max }
    }
}

/// Como `frame_with`, con la respiración de fábrica.
pub fn frame(l: &Lighting, t: f32) -> Option<Lighting> {
    frame_with(l, t, Breath::default())
}

/// Luz fija que toca en el instante `t` (segundos) para un efecto animado.
/// `None` si el efecto no se anima (fijo o apagado).
/// El color a `k` (0–1) entre el nivel mínimo y el máximo.
fn dim(c: Rgb, b: Breath, k: f32) -> Rgb {
    let (lo, hi) = (b.min as f32 / 100.0, b.max as f32 / 100.0);
    let level = lo + (hi - lo) * k;
    let s = |v: u8| (v as f32 * level).round() as u8;
    Rgb::new(s(c.r), s(c.g), s(c.b))
}

/// Mezcla de dos colores: 0 es `a` y 1 es `b`.
fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k.clamp(0.0, 1.0)).round() as u8;
    Rgb::new(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b))
}

/// Recorre una lista de colores que se cierra sobre sí misma. `hold` (0–1) es la parte de cada
/// tramo en la que el color se queda quieto.
fn along(colors: &[Rgb], turn: f32, hold: f32) -> Rgb {
    let x = turn.rem_euclid(1.0) * colors.len() as f32;
    let i = (x as usize).min(colors.len() - 1);
    let k = ((x - i as f32 - hold) / (1.0 - hold)).clamp(0.0, 1.0);
    mix(colors[i], colors[(i + 1) % colors.len()], k * k * (3.0 - 2.0 * k))
}

/// El más fuerte de unos destellos con forma de campana.
fn flashes(list: &[(f32, f32)], t: f32, wide: f32) -> f32 {
    list.iter().map(|(at, k)| k * (-((t - at) / wide).powi(2)).exp()).fold(0.0, f32::max)
}

/// Color puro del círculo cromático (0–1).
fn wheel(turn: f32) -> Rgb {
    let h = turn.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h.rem_euclid(2.0) - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let s = |v: f32| (v * 255.0).round() as u8;
    Rgb::new(s(r), s(g), s(b))
}

pub fn frame_with(l: &Lighting, t: f32, breath: Breath) -> Option<Lighting> {
    let color = match l.effect {
        Effect::Breathing => dim(l.color, breath, 0.5 - 0.5 * (std::f32::consts::TAU * t / BREATH_S).cos()),
        Effect::Heartbeat => {
            // Latido fuerte, latido flojo y pausa.
            let beat = |at: f32| (-((t - at) / 0.14).powi(2)).exp();
            dim(l.color, breath, beat(0.5).max(0.7 * beat(0.95)))
        }
        Effect::Candle => {
            // Ondas que no coinciden entre sí pero que cierran juntas cada `CANDLE_S`.
            let wave = |k: f32, at: f32| (std::f32::consts::TAU * (k * t / CANDLE_S + at)).sin();
            let n = 0.5 * wave(23.0, 0.0) + 0.3 * wave(41.0, 0.3) + 0.2 * wave(67.0, 0.7);
            dim(l.color, Breath { min: 45, max: 100 }, 0.5 + 0.5 * n)
        }
        // Hacia atrás (rojo, violeta, azul…): es el sentido del teclado, que no se puede cambiar.
        Effect::ColorCycle => wheel(-t / CYCLE_S),
        // El color aguanta quieto y cambia deprisa: así se ve avanzar el cambio de pieza en pieza.
        Effect::Wave | Effect::Ocean | Effect::Neon => {
            let (colors, hold) = steps(l.effect)?;
            along(colors, t / period(l.effect) as f32, hold)
        }
        Effect::Aurora => wheel(0.58 + 0.2 * (std::f32::consts::TAU * t / AURORA_S).sin()),
        Effect::Fire => {
            let wave = |k: f32, at: f32| (std::f32::consts::TAU * (k * t / FIRE_S + at)).sin();
            let k = 0.5 + 0.5 * (0.5 * wave(7.0, 0.0) + 0.3 * wave(17.0, 0.4) + 0.2 * wave(31.0, 0.1));
            if k < 0.5 { mix(FIRE[0], FIRE[1], k * 2.0) } else { mix(FIRE[1], FIRE[2], k * 2.0 - 1.0) }
        }
        Effect::Sunset => along(&SUNSET, t / SUNSET_S, 0.0),
        Effect::Party => along(&PARTY, t / PARTY_S, 0.6),
        Effect::Chase => {
            // Se enciende de golpe, deja una estela corta y se apaga del todo. Un LED al 10 % ya
            // parece medio encendido, así que la bajada va elevada para que la estela no emborrone.
            let t = t.rem_euclid(CHASE_S);
            let k = if t < CHASE_UP { t / CHASE_UP } else { (1.0 - (t - CHASE_UP) / CHASE_TAIL).max(0.0) };
            dim(l.color, Breath { min: 0, max: 100 }, k.powf(2.2))
        }
        Effect::Stars => mix(dim(l.color, Breath { min: 28, max: 28 }, 0.0), mix(l.color, Rgb::new(255, 255, 255), 0.55), flashes(&GLINTS, t, 0.4)),
        Effect::Storm => {
            let sway = 0.75 + 0.25 * (std::f32::consts::TAU * 2.0 * t / STORM_S).sin();
            mix(mix(Rgb::new(0, 0, 0), NIGHT, sway), LIGHTNING, flashes(&BOLTS, t, 0.13))
        }
        Effect::Static | Effect::Off => return None,
    };
    Some(Lighting { effect: Effect::Static, color, brightness: l.brightness })
}

/// Lo que se elige de las animaciones: niveles de la respiración y velocidad de cada efecto en %.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tuning {
    pub breath: Breath,
    pub speed: std::collections::BTreeMap<String, u16>,
    /// Duración real del ciclo en ms, copiada del teclado. Manda sobre `speed`.
    pub beat: std::collections::BTreeMap<String, u32>,
    /// Lo que tarda en cambiar de una luz a otra, en ms (0 = de golpe).
    pub fade_ms: u32,
}

pub const SPEED_MIN: u16 = 25;
pub const SPEED_MAX: u16 = 300;

impl Tuning {
    pub fn speed_of(&self, e: Effect) -> u16 {
        if self.beat.contains_key(e.id()) {
            return (self.rate(e) * 100.0).round() as u16;
        }
        self.speed.get(e.id()).copied().unwrap_or(100).clamp(SPEED_MIN, SPEED_MAX)
    }

    /// Cuántas veces más rápido que a velocidad normal.
    fn rate(&self, e: Effect) -> f64 {
        match self.beat.get(e.id()) {
            Some(ms) => period(e) / (*ms as f64 / 1000.0).clamp(0.5, 120.0),
            None => self.speed_of(e) as f64 / 100.0,
        }
    }
}

/// Segundos (a velocidad normal) tras los que el efecto vuelve a empezar igual.
fn period(e: Effect) -> f64 {
    match e {
        Effect::Breathing => BREATH_S as f64,
        Effect::ColorCycle => CYCLE_S as f64,
        Effect::Wave => WAVE_S as f64,
        Effect::Heartbeat => HEART_S as f64,
        Effect::Candle => CANDLE_S as f64,
        Effect::Aurora => AURORA_S as f64,
        Effect::Fire => FIRE_S as f64,
        Effect::Ocean => OCEAN_S as f64,
        Effect::Sunset => SUNSET_S as f64,
        Effect::Neon => NEON_S as f64,
        Effect::Chase => CHASE_S as f64,
        Effect::Stars => STARS_S as f64,
        Effect::Storm => STORM_S as f64,
        Effect::Party => PARTY_S as f64,
        Effect::Static | Effect::Off => 1.0,
    }
}

/// Segundos que tarda el efecto en ir de la primera pieza a la última. En los que avanzan en orden
/// es menos que un cambio de color: así solo hay un cambio en marcha y se ve por dónde va.
fn run_time(e: Effect) -> f64 {
    match e {
        Effect::Wave => 3.4,
        Effect::Ocean => 4.0,
        Effect::Neon => 2.4,
        Effect::Fire => 2.2,
        e if e.travels() => period(e),
        _ => 0.0,
    }
}

/// Colores de los efectos que avanzan color a color y qué parte de cada uno se queda quieto.
fn steps(e: Effect) -> Option<(&'static [Rgb], f32)> {
    match e {
        Effect::Wave => Some((&WAVE, 0.86)),
        Effect::Ocean => Some((&OCEAN, 0.6)),
        Effect::Neon => Some((&NEON, 0.65)),
        _ => None,
    }
}

/// ¿Deja este efecto que la luz recorra la barra? Tiene que haber un rato en que nada más cambie.
pub fn crosses(e: Effect) -> bool {
    e == Effect::Chase || steps(e).is_some()
}

/// Reloj común de las animaciones. Lleva por dónde va cada efecto, así que cambiar la velocidad
/// lo acelera o frena desde donde está en vez de saltar a otro punto.
#[derive(Debug, Clone, Default)]
pub struct Player {
    pub tuning: Tuning,
    /// Efecto y turno de la barra que la luz recorre de punta a punta, si hay una.
    pub bar: Option<(Effect, f32)>,
    phase: std::collections::BTreeMap<&'static str, f64>,
    last: Option<f64>,
    /// Tiempo perdido en paradas, que se recupera poco a poco para no salirse del compás.
    debt: f64,
}

impl Player {
    pub fn new(tuning: Tuning) -> Player {
        Player { tuning, ..Default::default() }
    }

    /// Turno de la barra en este efecto.
    fn bar_in(&self, e: Effect) -> Option<f32> {
        self.bar.filter(|b| b.0 == e).map(|b| b.1)
    }

    /// Segundos entre la primera pieza y la última. Con la barra, siempre antes del color siguiente.
    fn run(&self, e: Effect) -> f64 {
        match steps(e).filter(|_| self.bar_in(e).is_some()) {
            Some((c, _)) => run_time(e).min(0.95 * period(e) / c.len() as f64),
            None => run_time(e),
        }
    }

    /// Lo que se alarga la vuelta, o cada color, para que la barra vaya sola.
    fn pause(&self, e: Effect) -> f64 {
        let sweep = SWEEP_S * self.tuning.rate(e);
        match steps(e) {
            // Cruza, y entonces empieza a cambiar la pieza siguiente (que va una décima de vuelta detrás).
            Some((c, hold)) => sweep + period(e) / c.len() as f64 * (1.0 - hold as f64) - 0.1 * self.run(e),
            None => SWEEP_LEAD - SWEEP_GAP + sweep,
        }
    }

    /// Segundos de una vuelta entera del efecto.
    fn lap(&self, e: Effect) -> f64 {
        let times = steps(e).map_or(1, |s| s.0.len()) as f64;
        if self.bar_in(e).is_some() { period(e) + times * self.pause(e) } else { period(e) }
    }

    /// Tiempo del efecto en la pieza que tiene el turno `place`.
    fn local(&self, e: Effect, place: f32) -> f64 {
        let late = match self.bar_in(e) {
            Some(b) if place > b => self.pause(e),
            Some(b) if place == b && e == Effect::Chase => SWEEP_LEAD,
            _ => 0.0,
        };
        let t = self.phase.get(e.id()).copied().unwrap_or(0.0);
        (t - place as f64 * self.run(e) - late).rem_euclid(self.lap(e))
    }

    /// En los que avanzan color a color: cuál toca y cuánto hace que llegó.
    fn step(&self, e: Effect, place: f32) -> Option<(usize, f64)> {
        let n = steps(e)?.0.len();
        let one = self.lap(e) / n as f64;
        let t = self.local(e, place);
        let i = ((t / one) as usize).min(n - 1);
        Some((i, t - i as f64 * one))
    }

    /// ¿Es esta la pieza que la luz recorre de punta a punta?
    pub fn is_bar(&self, l: &Lighting, place: f32) -> bool {
        self.bar_in(l.effect) == Some(place)
    }

    /// Por dónde va la luz en la barra (0–1) y de qué color, mientras la recorre.
    pub fn sweep(&self, l: &Lighting, place: f32) -> Option<(f32, Rgb)> {
        if !self.is_bar(l, place) {
            return None;
        }
        let (since, color) = match self.step(l.effect, place) {
            Some((i, since)) => (since, steps(l.effect)?.0[i]),
            None => (self.local(l.effect, place), l.color),
        };
        let k = since / (SWEEP_S * self.tuning.rate(l.effect));
        (k < 1.0).then_some((k as f32, color))
    }

    /// Avanza hasta `now` (segundos). Tras una parada sigue donde estaba, sin saltar.
    pub fn advance(&mut self, now: f64) {
        // Como mucho 50 ms por paso: si algo para el hilo, la luz se detiene un instante pero no salta.
        // Lo perdido se recupera después yendo un pelo más deprisa; tras una suspensión, no.
        let raw = self.last.map_or(0.0, |l| (now - l).max(0.0));
        let step = raw.min(0.05);
        self.debt = if raw > 2.0 { 0.0 } else { self.debt + raw - step };
        let extra = self.debt.min(step * 0.1);
        self.debt -= extra;
        let dt = step + extra;
        self.last = Some(now);
        for e in Effect::ALL {
            let (rate, lap) = (self.tuning.rate(*e), self.lap(*e));
            let p = self.phase.entry(e.id()).or_insert(0.0);
            *p = (*p + dt * rate) % lap;
        }
    }

    /// Coloca el efecto donde toca si su punto álgido fue hace `since` segundos:
    /// lo más encendido al respirar, el rojo en el arcoíris.
    pub fn align(&mut self, e: Effect, since: f64) {
        let top = if e == Effect::Breathing { period(e) / 2.0 } else { 0.0 };
        self.phase.insert(e.id(), (top + since * self.tuning.rate(e)).rem_euclid(self.lap(e)));
        self.debt = 0.0;
    }

    /// Color de este instante. `place` (0–1) es el turno de la pieza: 0 es la primera.
    pub fn frame(&self, l: &Lighting, place: f32) -> Option<Lighting> {
        // La barra la mueve el chip: el resto del tiempo, a oscuras.
        if self.is_bar(l, place) {
            return Some(Lighting { effect: Effect::Static, color: Rgb::new(0, 0, 0), brightness: l.brightness });
        }
        let mut t = self.local(l.effect, place);
        if self.bar_in(l.effect).is_some() {
            t = match self.step(l.effect, place) {
                // Lo que se alarga cada color, se lo pasa quieto.
                Some((i, since)) => i as f64 * period(l.effect) / steps(l.effect)?.0.len() as f64 + (since - self.pause(l.effect)).max(0.0),
                None => t.min(period(l.effect) - 0.01),
            };
        }
        frame_with(l, t as f32, self.tuning.breath)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(effect: Effect) -> Lighting {
        Lighting { effect, color: Rgb::new(200, 100, 0), brightness: 80 }
    }

    #[test]
    fn still_effects_are_left_to_the_device() {
        assert_eq!(frame(&l(Effect::Static), 1.0), None);
        assert_eq!(frame(&l(Effect::Off), 1.0), None);
    }

    #[test]
    fn breathing_goes_from_almost_dark_to_the_full_colour_and_back() {
        let low = frame(&l(Effect::Breathing), 0.0).unwrap();
        let top = frame(&l(Effect::Breathing), BREATH_S / 2.0).unwrap();
        let again = frame(&l(Effect::Breathing), BREATH_S).unwrap();
        assert_eq!((top.effect, top.color, top.brightness), (Effect::Static, Rgb::new(200, 100, 0), 80));
        assert_eq!((low.color.r, low.color.g, low.color.b), (24, 12, 0), "baja al 12 %: más abajo los LED van a saltos");
        assert_eq!(low, again, "se repite cada {BREATH_S} s");
    }

    #[test]
    fn breathing_can_go_fully_dark_or_stay_bright() {
        let at = |t: f32, b: Breath| frame_with(&l(Effect::Breathing), t, b).unwrap().color;
        assert_eq!(at(0.0, Breath::new(0, 100)), Rgb::new(0, 0, 0), "mínimo 0: se apaga del todo");
        assert_eq!(at(0.0, Breath::new(50, 80)), Rgb::new(100, 50, 0));
        assert_eq!(at(BREATH_S / 2.0, Breath::new(50, 80)), Rgb::new(160, 80, 0), "máximo 80: no llega al color entero");
        assert_eq!(Breath::new(90, 40), Breath { min: 40, max: 40 }, "el mínimo nunca pasa del máximo");
        assert_eq!(Breath::new(10, 250), Breath { min: 10, max: 100 });
        assert_eq!(at(1.0, Breath::default()), frame(&l(Effect::Breathing), 1.0).unwrap().color);
    }

    #[test]
    fn at_thirty_frames_a_second_no_step_is_visible() {
        let white = |e| Lighting { effect: e, color: Rgb::new(255, 255, 255), brightness: 100 };
        for (e, max) in [(Effect::Breathing, 6), (Effect::ColorCycle, 6)] {
            let mut prev = frame(&white(e), 0.0).unwrap().color;
            for i in 1..600 {
                let c = frame(&white(e), i as f32 / 30.0).unwrap().color;
                let step = c.r.abs_diff(prev.r).max(c.g.abs_diff(prev.g)).max(c.b.abs_diff(prev.b));
                assert!(step <= max, "{e:?}: salto de {step} en el fotograma {i}");
                prev = c;
            }
        }
    }

    fn run(p: &mut Player, from: f64, secs: f64) {
        for i in 1..=(secs * 60.0) as usize {
            p.advance(from + i as f64 / 60.0);
        }
    }

    #[test]
    fn speed_changes_the_pace_of_that_effect_only() {
        let at = |speed: &[(&str, u16)], e: Effect, secs: f64| {
            let mut p = Player::new(Tuning { speed: speed.iter().map(|(k, v)| (k.to_string(), *v)).collect(), ..Default::default() });
            p.advance(0.0);
            run(&mut p, 0.0, secs);
            p.frame(&l(e), 0.0).unwrap().color
        };
        let near = |a: Rgb, b: Rgb| a.r.abs_diff(b.r) <= 3 && a.g.abs_diff(b.g) <= 3 && a.b.abs_diff(b.b) <= 3;
        assert!(near(at(&[("breathing", 200)], Effect::Breathing, 1.0), Rgb::new(200, 100, 0)), "al doble, llega arriba en la mitad");
        assert!(near(at(&[], Effect::Breathing, 2.0), Rgb::new(200, 100, 0)));
        assert_eq!(at(&[("breathing", 200)], Effect::ColorCycle, 2.0), at(&[], Effect::ColorCycle, 2.0));
    }

    #[test]
    fn changing_the_speed_or_a_stall_never_jumps() {
        let white = |e| Lighting { effect: e, color: Rgb::new(255, 255, 255), brightness: 100 };
        for e in [Effect::Breathing, Effect::ColorCycle, Effect::Wave, Effect::Aurora] {
            let mut p = Player::new(Tuning::default());
            p.advance(0.0);
            run(&mut p, 0.0, 777.3);
            let a = p.frame(&white(e), 0.3).unwrap().color;
            p.tuning.speed.insert(e.id().into(), 300);
            p.advance(777.3 + 5.0);
            let b = p.frame(&white(e), 0.3).unwrap().color;
            let step = a.r.abs_diff(b.r).max(a.g.abs_diff(b.g)).max(a.b.abs_diff(b.b));
            assert!(step <= 24, "{e:?}: salto de {step}");
        }
        let mut p = Player::new(Tuning::default());
        p.advance(0.0);
        run(&mut p, 0.0, 1.0);
        assert_ne!(p.frame(&white(Effect::Breathing), 0.0), Player::default().frame(&white(Effect::Breathing), 0.0), "y se mueve");
    }

    #[test]
    fn the_rest_can_follow_the_keyboard_beat() {
        let mut p = Player::new(Tuning { beat: [("breathing".to_string(), 3700)].into(), ..Default::default() });
        p.advance(0.0);
        p.align(Effect::Breathing, 0.0);
        let top = Rgb::new(200, 100, 0);
        assert_eq!(p.frame(&l(Effect::Breathing), 0.0).unwrap().color, top);
        // 100 ciclos después, con un parón de 0,4 s por medio, sigue en lo alto a la vez.
        run(&mut p, 0.0, 100.0);
        run(&mut p, 100.4, 370.0 - 100.4);
        let c = p.frame(&l(Effect::Breathing), 0.0).unwrap().color;
        assert!(top.r - c.r <= 2, "{c:?}");
        assert_eq!(p.tuning.speed_of(Effect::Breathing), 108);
    }

    #[test]
    fn new_effects_are_smooth_and_loop_without_a_seam() {
        let white = |e| Lighting { effect: e, color: Rgb::new(255, 255, 255), brightness: 100 };
        for (e, max) in [(Effect::Heartbeat, 28), (Effect::Candle, 10), (Effect::Wave, 16), (Effect::Aurora, 4), (Effect::Fire, 14), (Effect::Ocean, 4), (Effect::Sunset, 4), (Effect::Neon, 9), (Effect::Chase, 56), (Effect::Stars, 7), (Effect::Storm, 28), (Effect::Party, 12)] {
            let at = |t: f32| frame_with(&white(e), t, Breath::default()).unwrap();
            let n = (period(e) * 60.0) as usize;
            let mut prev = at(0.0).color;
            let mut moved = 0u8;
            for i in 1..=n {
                let f = at(i as f32 / 60.0);
                assert_eq!(f.effect, Effect::Static);
                let step = f.color.r.abs_diff(prev.r).max(f.color.g.abs_diff(prev.g)).max(f.color.b.abs_diff(prev.b));
                assert!(step <= max, "{e:?}: salto de {step} en el fotograma {i}");
                moved = moved.max(step);
                prev = f.color;
            }
            assert!(moved > 0, "{e:?} no se mueve");
            let (a, b) = (at(0.0).color, at(period(e) as f32).color);
            assert!(a.r.abs_diff(b.r) <= 2 && a.g.abs_diff(b.g) <= 2 && a.b.abs_diff(b.b) <= 2, "{e:?}: costura al repetirse");
        }
    }

    #[test]
    fn the_wave_reaches_each_device_at_a_different_time() {
        let p = Player::default();
        assert_ne!(p.frame(&l(Effect::Wave), 0.0), p.frame(&l(Effect::Wave), 0.5));
        assert_eq!(p.frame(&l(Effect::Aurora), 0.0), p.frame(&l(Effect::Aurora), 0.5), "los demás van a la vez");
    }

    #[test]
    fn every_travelling_effect_differs_between_devices() {
        for e in Effect::ALL.iter().filter(|e| e.travels()) {
            let mut p = Player::default();
            let differs = (0..60).any(|i| {
                run(&mut p, i as f64 * 0.3, 0.3);
                p.frame(&l(*e), 0.0) != p.frame(&l(*e), 0.4)
            });
            assert!(differs, "{e:?}");
        }
    }

    /// Lo que se ve en nueve piezas: el destello pasa por todas en orden y casi solo hay una encendida.
    #[test]
    fn the_chase_goes_piece_by_piece_with_the_rest_dark() {
        let place = |i: usize| i as f32 / 9.0 * 0.8;
        let mut p = Player::default();
        let (mut order, mut most) = (vec![], 0);
        for i in 0..(CHASE_S * 60.0) as usize {
            p.advance(i as f64 / 60.0);
            let k: Vec<u8> = (0..9).map(|n| p.frame(&l(Effect::Chase), place(n)).unwrap().color.r).collect();
            most = most.max(k.iter().filter(|v| **v > 60).count());
            let top = (0..9).max_by_key(|n| k[*n]).unwrap();
            if k[top] > 120 && order.last() != Some(&top) {
                order.push(top);
            }
        }
        assert_eq!(order, (0..9).collect::<Vec<_>>());
        assert!(most <= 2, "{most} encendidas a la vez");
    }

    /// La barra tiene la placa para ella sola: de lo contrario, el chip empezaría de nuevo.
    #[test]
    fn while_the_light_crosses_the_bar_everything_else_is_dark() {
        for (speed, circle) in [(100, false), (25, false), (300, false), (100, true), (300, true)] {
            let n = 8;
            let place = |i: usize| i as f32 * if circle { 1.0 } else { 0.95 } / n as f32;
            for bar in 0..n {
                let mut p = Player::new(Tuning { speed: [("chase".to_string(), speed)].into(), ..Default::default() });
                p.bar = Some((Effect::Chase, place(bar)));
                let (mut order, mut crossing, mut long) = (vec![], 0, 0);
                for i in 0..60 * 60 {
                    p.advance(i as f64 / 60.0);
                    let lit: Vec<usize> = (0..n).filter(|k| p.frame(&l(Effect::Chase), place(*k)).unwrap().color.r > 2).collect();
                    let who = match p.sweep(&l(Effect::Chase), place(bar)) {
                        Some(_) => {
                            assert!(lit.is_empty(), "velocidad {speed}, barra {bar}: {lit:?} encendidas");
                            crossing += 1;
                            Some(bar)
                        }
                        None => {
                            long = long.max(std::mem::take(&mut crossing));
                            lit.last().copied().filter(|k| p.frame(&l(Effect::Chase), place(*k)).unwrap().color.r > 120)
                        }
                    };
                    if let Some(w) = who.filter(|w| order.last() != Some(w)) {
                        order.push(w);
                    }
                }
                assert!((130..=134).contains(&long), "dura siempre lo mismo: {long} fotogramas a {speed}");
                let from = order.iter().position(|k| *k == 0).unwrap();
                if speed <= 100 {
                    assert_eq!(order[from..from + n], (0..n).collect::<Vec<_>>(), "barra {bar}");
                }
            }
        }
    }

    /// En los demás efectos en orden: cambia una pieza tras otra, y mientras la luz cruza no cambia ninguna.
    #[test]
    fn each_new_colour_also_crosses_the_bar_in_its_turn() {
        for e in [Effect::Wave, Effect::Ocean, Effect::Neon] {
            for (speed, circle) in [(100, false), (25, false), (300, false), (100, true)] {
                let n = 8;
                let place = |i: usize| i as f32 * if circle { 1.0 } else { 0.95 } / n as f32;
                for bar in 0..n {
                    let who = format!("{e:?} a {speed}, barra {bar}");
                    let mut p = Player::new(Tuning { speed: [(e.id().to_string(), speed)].into(), ..Default::default() });
                    p.bar = Some((e, place(bar)));
                    let colors = steps(e).unwrap().0;
                    let now = |p: &Player| (0..n).filter(|k| *k != bar).map(|k| (k, p.frame(&l(e), place(k)).unwrap().color)).collect::<Vec<_>>();
                    p.advance(0.0);
                    let (mut before, mut crossing, mut long, mut order) = (now(&p), 0, 0, vec![]);
                    for i in 1..60 * 40 {
                        p.advance(i as f64 / 60.0);
                        let c = now(&p);
                        for (k, _) in c.iter().zip(&before).filter(|(a, b)| a.1 != b.1 && colors.contains(&a.1)).map(|(a, _)| a) {
                            order.push(*k);
                        }
                        match p.sweep(&l(e), place(bar)) {
                            Some((_, color)) => {
                                if crossing > 0 {
                                    assert_eq!(c, before, "{who}: algo cambia mientras cruza");
                                } else {
                                    order.push(bar);
                                }
                                assert!(colors.contains(&color));
                                if bar > 0 {
                                    assert!(c.iter().filter(|x| x.0 < bar).all(|x| x.1 == color), "{who}: las de antes ya tienen el color que cruza");
                                }
                                crossing += 1;
                            }
                            None => long = long.max(std::mem::take(&mut crossing)),
                        }
                        before = c;
                    }
                    assert!((130..=134).contains(&long), "{who}: {long} fotogramas");
                    if speed <= 100 {
                        // De camino a su color puede pasar por otro de la lista: cuenta una vez.
                        order.dedup();
                        let from = order.iter().position(|k| *k == 0).unwrap();
                        assert!(order[from..].windows(2).all(|w| w[1] == (w[0] + 1) % n), "{who}: {order:?}");
                    }
                }
            }
        }
    }

    /// Con los colores en cadena nunca hay más de dos a la vez: el que llega y el que se va.
    #[test]
    fn in_the_wave_one_colour_pushes_the_other_out_in_order() {
        let mut p = Player::default();
        for i in 0..(WAVE_S * 60.0) as usize {
            p.advance(i as f64 / 60.0);
            let c: Vec<Rgb> = (0..9).map(|n| p.frame(&l(Effect::Wave), n as f32 / 9.0 * 0.8).unwrap().color).collect();
            let full: Vec<usize> = c.iter().filter_map(|c| WAVE.iter().position(|w| w == c)).collect();
            assert!(full.len() >= 7, "solo cambian una o dos a la vez: {c:?}");
            let turns = full.windows(2).filter(|w| w[0] != w[1]).count();
            assert!(turns <= 1, "un solo frente: {full:?}");
            assert!(full.windows(2).all(|w| w[0] == w[1] || w[0] == (w[1] + 1) % 6), "el nuevo entra por la primera: {full:?}");
        }
    }

    #[test]
    fn lightning_flashes_less_than_three_times_a_second_even_at_full_speed() {
        let top = SPEED_MAX as f32 / 100.0;
        for at in BOLTS.iter().map(|b| b.0) {
            let near = BOLTS.iter().filter(|b| (b.0 - at) >= 0.0 && (b.0 - at) / top < 1.0).count();
            assert!(near < 3);
        }
    }

    #[test]
    fn effects_with_their_own_colours_ignore_the_chosen_one() {
        let other = |e| Lighting { effect: e, color: Rgb::new(0, 255, 0), brightness: 80 };
        for e in Effect::ALL.iter().filter(|e| !matches!(e, Effect::Static | Effect::Off)) {
            let same = (0..40).all(|i| frame(&l(*e), i as f32 * 0.2) == frame(&other(*e), i as f32 * 0.2));
            assert_eq!(same, e.native() == Effect::ColorCycle, "{e:?}");
        }
    }

    #[test]
    fn colour_cycle_walks_the_rainbow_ignoring_the_chosen_colour() {
        let at = |t: f32| frame(&l(Effect::ColorCycle), t).unwrap().color;
        assert_eq!(at(0.0), Rgb::new(255, 0, 0));
        assert_eq!(at(CYCLE_S / 3.0), Rgb::new(0, 0, 255), "en el sentido del teclado");
        assert_eq!(at(CYCLE_S * 2.0 / 3.0), Rgb::new(0, 255, 0));
        assert_eq!(frame(&l(Effect::ColorCycle), 1.0).unwrap().effect, Effect::Static);
    }
}
