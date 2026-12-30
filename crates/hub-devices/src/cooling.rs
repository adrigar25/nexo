//! Velocidad de la bomba y los ventiladores según la temperatura del procesador: por puestos
//! (Automático) o con la curva del usuario (Personalizado).
//!
//! La refrigeración guarda cada cambio en su memoria, así que cambia lo menos posible: va por
//! pasos, sube en cuanto hace falta y baja solo tras un rato tranquilo.

use std::time::{Duration, Instant};

/// Media a partir de la que el Automático pasa a Normal y a Máximo.
pub const UP: [f32; 2] = [55.0, 75.0];
/// Mínimos de la bomba y de los ventiladores, en %.
pub const FLOOR: Speeds = (60, 40);
/// Bomba y ventiladores mientras no se sabe la temperatura.
pub const SAFE: Speeds = (75, 55);
/// Para bajar tiene que quedarse estos grados por debajo.
const LEVEL_MARGIN: f32 = 7.0;
const CURVE_MARGIN: f32 = 4.0;
const CALM: Duration = Duration::from_secs(30);
/// Entre una subida y la siguiente.
const RISE_EVERY: Duration = Duration::from_secs(3);
/// Segundos de la media: un pico de un instante no cuenta.
const SMOOTH: f32 = 8.0;
/// Sin temperatura durante este rato no se puede seguir en silencio.
const BLIND: Duration = Duration::from_secs(10);

/// % de la bomba y % de los ventiladores.
pub type Speeds = (u8, u8);

/// Temperaturas de los puntos de la curva. En la última va siempre todo al 100 %.
pub const TEMPS: [f32; 7] = [30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0];
/// Los que se pueden mover.
pub const POINTS: usize = TEMPS.len() - 1;
/// Los cambios van de cinco en cinco.
pub const STEP: u8 = 5;

/// La curva del usuario. Nunca baja al subir la temperatura ni pasa de los mínimos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Curve {
    pub pump: [u8; POINTS],
    pub fan: [u8; POINTS],
}

impl Default for Curve {
    fn default() -> Self {
        Curve { pump: [60, 60, 65, 75, 85, 100], fan: [40, 40, 45, 55, 75, 100] }
    }
}

impl Curve {
    pub fn line(&self, fan: bool) -> &[u8; POINTS] {
        if fan { &self.fan } else { &self.pump }
    }

    /// Mueve un punto; los de los lados se apartan para que la curva nunca baje.
    pub fn set(&mut self, fan: bool, i: usize, v: u8) {
        if i >= POINTS {
            return;
        }
        let lo = if fan { FLOOR.1 } else { FLOOR.0 };
        let v = (((v as u16 + STEP as u16 / 2) / STEP as u16 * STEP as u16) as u8).clamp(lo, 100);
        let line = if fan { &mut self.fan } else { &mut self.pump };
        for (k, p) in line.iter_mut().enumerate() {
            *p = if k == i { v } else if k < i { (*p).min(v) } else { (*p).max(v) };
        }
    }

    /// Bomba y ventiladores a esa temperatura, sin redondear.
    pub fn at(&self, t: f32) -> (f32, f32) {
        let one = |line: &[u8; POINTS]| {
            let y = |i: usize| line.get(i).map_or(100.0, |v| *v as f32);
            if t <= TEMPS[0] {
                return y(0);
            }
            for i in 1..TEMPS.len() {
                if t <= TEMPS[i] {
                    return y(i - 1) + (y(i) - y(i - 1)) * (t - TEMPS[i - 1]) / (TEMPS[i] - TEMPS[i - 1]);
                }
            }
            100.0
        };
        (one(&self.pump), one(&self.fan))
    }

    /// Cómo se guarda: `60,60,65,75,85,100;40,40,45,55,75,100`.
    pub fn text(&self) -> String {
        let one = |l: &[u8; POINTS]| l.map(|v| v.to_string()).join(",");
        format!("{};{}", one(&self.pump), one(&self.fan))
    }

    /// `None` si no son seis números y seis números; lo que se salga de los límites se corrige.
    pub fn parse(s: &str) -> Option<Curve> {
        let (p, f) = s.split_once(';')?;
        let one = |s: &str| -> Option<[u8; POINTS]> { s.split(',').map(|v| v.trim().parse().ok()).collect::<Option<Vec<u8>>>()?.try_into().ok() };
        let (pump, fan) = (one(p)?, one(f)?);
        let mut c = Curve { pump: [FLOOR.0; POINTS], fan: [FLOOR.1; POINTS] };
        for i in 0..POINTS {
            // De izquierda a derecha y sin bajar del anterior.
            let before = |l: &[u8; POINTS]| if i == 0 { 0 } else { l[i - 1] };
            let (bp, bf) = (before(&c.pump), before(&c.fan));
            c.set(false, i, pump[i].min(100).max(bp));
            c.set(true, i, fan[i].min(100).max(bf));
        }
        Some(c)
    }
}

/// Qué manda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    Levels,
    Curve(Curve),
}

impl Plan {
    fn target(&self, t: f32) -> Speeds {
        match self {
            Plan::Levels => {
                let m = crate::lianli::MODES[UP.iter().filter(|l| t >= **l).count()];
                (m.1, m.2)
            }
            Plan::Curve(c) => {
                // Hacia arriba: nunca menos de lo que pide la curva.
                let up = |v: f32| ((v / STEP as f32 - 0.001).ceil() * STEP as f32).clamp(0.0, 100.0) as u8;
                let (p, f) = c.at(t);
                (up(p).max(FLOOR.0), up(f).max(FLOOR.1))
            }
        }
    }
    fn margin(&self) -> f32 {
        match self {
            Plan::Levels => LEVEL_MARGIN,
            Plan::Curve(_) => CURVE_MARGIN,
        }
    }
}

fn higher(a: Speeds, b: Speeds) -> Speeds {
    (a.0.max(b.0), a.1.max(b.1))
}

pub struct Auto {
    plan: Plan,
    now: Speeds,
    avg: Option<f32>,
    seen: Instant,
    calm: Option<Instant>,
    raised: Option<Instant>,
    /// Falta la primera temperatura: con ella se coloca donde toca sin esperar.
    fresh: bool,
}

impl Auto {
    pub fn new(plan: Plan, temp: Option<f32>, now: Instant) -> Auto {
        let mut a = Auto { plan, now: SAFE, avg: None, seen: now, calm: None, raised: None, fresh: true };
        a.step(temp, now);
        a
    }
    pub fn speeds(&self) -> Speeds {
        self.now
    }
    pub fn plan(&self) -> Plan {
        self.plan
    }
    /// Cambia la curva sin perder la temperatura que ya se sabe, y se coloca donde toca.
    pub fn follow(&mut self, plan: Plan) {
        self.plan = plan;
        self.calm = None;
        self.now = self.avg.map_or(higher(self.now, SAFE), |t| plan.target(t));
    }
    /// Una lectura de ahora mismo; `Some(velocidades)` = hay que cambiar.
    pub fn step(&mut self, temp: Option<f32>, now: Instant) -> Option<Speeds> {
        let Some(t) = temp.filter(|t| (1.0..=125.0).contains(t)) else {
            if now.saturating_duration_since(self.seen) < BLIND {
                return None;
            }
            (self.avg, self.calm) = (None, None);
            return self.go(higher(self.now, SAFE));
        };
        let dt = now.saturating_duration_since(self.seen).as_secs_f32();
        self.seen = now;
        let avg = self.avg.map_or(t, |a| a + (t - a) * (1.0 - (-dt / SMOOTH).exp()));
        self.avg = Some(avg);
        if std::mem::take(&mut self.fresh) {
            return self.go(self.plan.target(avg));
        }
        let up = higher(self.now, self.plan.target(avg));
        if up != self.now {
            self.calm = None;
            if self.raised.is_some_and(|r| now.saturating_duration_since(r) < RISE_EVERY) {
                return None;
            }
            self.raised = Some(now);
            return self.go(up);
        }
        let down = self.plan.target(avg + self.plan.margin());
        let down = (down.0.min(self.now.0), down.1.min(self.now.1));
        if down == self.now {
            self.calm = None;
            return None;
        }
        if now.saturating_duration_since(*self.calm.get_or_insert(now)) < CALM {
            return None;
        }
        self.calm = None;
        self.go(down)
    }

    fn go(&mut self, to: Speeds) -> Option<Speeds> {
        (to != std::mem::replace(&mut self.now, to)).then_some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: Speeds = (60, 40);
    const FULL: Speeds = (100, 100);

    /// Da `temp` una vez por segundo durante `secs`; devuelve los cambios y cuándo.
    fn run(a: &mut Auto, from: &mut Instant, temp: Option<f32>, secs: u64) -> Vec<(u64, Speeds)> {
        (1..=secs)
            .filter_map(|s| {
                *from += Duration::from_secs(1);
                a.step(temp, *from).map(|l| (s, l))
            })
            .collect()
    }

    #[test]
    fn a_cool_processor_is_quiet_from_the_first_moment() {
        let mut t = Instant::now();
        assert_eq!(Auto::new(Plan::Levels, Some(30.0), t).speeds(), QUIET);
        assert_eq!(Auto::new(Plan::Levels, Some(90.0), t).speeds(), FULL);
        // Si la temperatura tarda en llegar, en cuanto llega.
        let mut a = Auto::new(Plan::Levels, None, t);
        assert_eq!(a.speeds(), SAFE);
        assert_eq!(run(&mut a, &mut t, Some(30.0), 60), [(1, QUIET)]);
    }

    #[test]
    fn it_calms_down_after_half_a_minute() {
        let mut t = Instant::now();
        let mut a = Auto::new(Plan::Levels, Some(60.0), t);
        assert_eq!(a.speeds(), SAFE);
        let c = run(&mut a, &mut t, Some(32.0), 60);
        assert_eq!(c.len(), 1, "{c:?}");
        assert!((30..=38).contains(&c[0].0) && c[0].1 == QUIET, "{c:?}");
    }

    #[test]
    fn heat_raises_it_within_seconds() {
        for plan in [Plan::Levels, Plan::Curve(Curve::default())] {
            let mut t = Instant::now();
            let mut a = Auto::new(plan, Some(40.0), t);
            let c = run(&mut a, &mut t, Some(92.0), 60);
            assert_eq!(a.speeds(), FULL, "{plan:?}");
            assert!(c.iter().find(|c| c.1 .0 >= 85).unwrap().0 <= 15, "{c:?}");
        }
    }

    #[test]
    fn a_short_spike_changes_nothing() {
        let mut t = Instant::now();
        let mut a = Auto::new(Plan::Levels, Some(40.0), t);
        assert!(run(&mut a, &mut t, Some(75.0), 2).is_empty());
        assert!(run(&mut a, &mut t, Some(42.0), 60).is_empty());
    }

    #[test]
    fn hovering_around_a_limit_does_not_keep_switching() {
        for plan in [Plan::Levels, Plan::Curve(Curve::default())] {
            let mut t = Instant::now();
            let mut a = Auto::new(plan, Some(40.0), t);
            let mut n = 0;
            for i in 0..200 {
                n += run(&mut a, &mut t, Some(if i % 2 == 0 { 53.5 } else { 56.0 }), 15).len();
            }
            assert!(n <= 4, "{plan:?}: {n} cambios");
        }
    }

    #[test]
    fn without_a_temperature_it_never_stays_quiet() {
        for plan in [Plan::Levels, Plan::Curve(Curve::default())] {
            let mut t = Instant::now();
            let mut a = Auto::new(plan, Some(35.0), t);
            assert_eq!(a.speeds(), QUIET);
            assert_eq!(run(&mut a, &mut t, None, 120), [(10, SAFE)]);
            // Con calor y sin lectura se queda donde estaba.
            run(&mut a, &mut t, Some(92.0), 60);
            assert!(run(&mut a, &mut t, None, 200).is_empty());
            assert_eq!(a.speeds(), FULL);
        }
    }

    #[test]
    fn a_nonsense_temperature_counts_as_none() {
        let mut t = Instant::now();
        let mut a = Auto::new(Plan::Levels, None, t);
        for bad in [f32::NAN, 0.0, -40.0, 400.0] {
            assert!(run(&mut a, &mut t, Some(bad), 90).is_empty(), "{bad}");
        }
        assert_eq!(a.speeds(), SAFE);
    }

    #[test]
    fn many_readings_in_a_row_are_not_time_passing() {
        let t = Instant::now();
        let mut a = Auto::new(Plan::Levels, Some(60.0), t);
        assert!((0..5000).all(|i| a.step(Some(40.0), t + Duration::from_millis(i)).is_none()));
    }

    #[test]
    fn the_curve_joins_its_points_and_ends_at_full_speed() {
        let c = Curve::default();
        assert_eq!(c.at(10.0), (60.0, 40.0));
        assert_eq!(c.at(65.0), (80.0, 65.0));
        assert_eq!(c.at(90.0), (100.0, 100.0));
        let quiet = Curve { pump: [60; POINTS], fan: [40; POINTS] };
        assert_eq!(quiet.at(80.0), (60.0, 40.0));
        assert_eq!(quiet.at(90.0), (100.0, 100.0), "con mucho calor va a tope, diga lo que diga");
        assert_eq!(Plan::Curve(quiet).target(85.0), (80, 70));
    }

    #[test]
    fn moving_a_point_pushes_its_neighbours() {
        let mut c = Curve::default();
        c.set(true, 2, 82);
        assert_eq!(c.fan, [40, 40, 80, 80, 80, 100]);
        c.set(true, 4, 43);
        assert_eq!(c.fan, [40, 40, 45, 45, 45, 100]);
        c.set(false, 5, 0);
        assert_eq!(c.pump, [60; POINTS], "nunca por debajo del mínimo");
        c.set(false, POINTS, 0);
        c.set(false, 0, 255);
        assert_eq!(c.pump, [100; POINTS]);
    }

    #[test]
    fn a_saved_curve_comes_back_and_a_broken_one_is_harmless() {
        let mut c = Curve::default();
        c.set(false, 3, 90);
        assert_eq!(Curve::parse(&c.text()), Some(c));
        for bad in ["", "60;40", "1,2,3,4,5,6", "a,b,c,d,e,f;1,2,3,4,5,6", "60,60,60,60,60,60,60;40,40,40,40,40,40"] {
            assert_eq!(Curve::parse(bad), None, "{bad}");
        }
        let c = Curve::parse("0,0,0,0,0,0;90,10,255,0,0,0").unwrap();
        assert_eq!((c.pump, c.fan), ([60; POINTS], [90, 90, 100, 100, 100, 100]));
    }

    #[test]
    fn whatever_the_curve_the_floors_hold() {
        let c = Curve { pump: [0; POINTS], fan: [0; POINTS] };
        for t in 1..=125 {
            let s = Plan::Curve(c).target(t as f32);
            assert!(s.0 >= FLOOR.0 && s.1 >= FLOOR.1 && s.0 <= 100 && s.1 <= 100, "{t}: {s:?}");
        }
    }

    #[test]
    fn changing_the_curve_takes_effect_at_once() {
        let mut t = Instant::now();
        let mut c = Curve::default();
        let mut a = Auto::new(Plan::Curve(c), Some(50.0), t);
        run(&mut a, &mut t, Some(50.0), 5);
        assert_eq!(a.speeds(), (65, 45));
        c.set(true, 2, 80);
        a.follow(Plan::Curve(c));
        assert_eq!(a.speeds(), (65, 80));
    }
}
