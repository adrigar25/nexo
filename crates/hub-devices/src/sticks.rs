//! Joysticks del mando: dónde están y cuánto se van solos del centro. Solo se escucha: no se le escribe nada.
//!
//! El drift va y viene, así que no se corrige el centro (crearía drift al otro lado): se mide hasta dónde
//! llega en reposo, sobre todo justo después de soltarlos, y con eso se sabe qué zona muerta hace falta.

use crate::transport::{enumerate_hid, open_hid, HidInfo};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Posición de un joystick, de -1 a 1 en cada eje.
pub type Pos = [f32; 2];

/// A partir de aquí lo está moviendo alguien: el drift no llega tan lejos.
const HELD: f32 = 0.35;
/// Hay que llevarlo hasta aquí para que cuente como movido.
const OUT: f32 = 0.6;
/// Segundos sin tocarlo del principio.
pub const STILL: f64 = 6.0;
/// Lo que tarda el muelle en pararse, y lo que se escucha después.
const SETTLE: f64 = 0.4;
const LISTEN: f64 = 1.2;
/// Lo último que se escucha no cuenta: puede ser la mano que vuelve.
const TAIL: f64 = 0.2;
/// Veces que hay que soltar cada joystick.
pub const RELEASES: usize = 6;

/// Los dos joysticks de un informe del DualShock 4, por cable (0x01) o por Bluetooth (0x01 corto o 0x11).
pub fn parse(r: &[u8]) -> Option<[Pos; 2]> {
    let at = match r.first()? {
        0x01 => 1,
        0x11 => 3,
        _ => return None,
    };
    let b = r.get(at..at + 4)?;
    // La misma escala que usa Steam, para que los números valgan allí.
    let axis = |v: u8| ((f32::from(v) * 257.0 - 32768.0) / 32767.0).clamp(-1.0, 1.0);
    Some([[axis(b[0]), axis(b[1])], [axis(b[2]), axis(b[3])]])
}

pub fn radius(p: Pos) -> f32 {
    p[0].hypot(p[1])
}

/// Zona muerta que pide ese drift, en %. Con margen de sobra: va y viene, y una prueba no pilla lo peor.
/// Nunca más de la mitad, que es hasta donde llega Steam.
pub fn dead_zone(worst: f32) -> u32 {
    ((worst * 150.0 + 3.0).ceil() as u32).min(50)
}

/// Número de serie, como lo escribe Steam en el nombre de su archivo.
fn serial(mac: &[u8]) -> Option<String> {
    let b = mac.get(1..7).filter(|b| b.iter().any(|x| *x != 0))?;
    Some(b.iter().rev().map(|x| format!("{x:02x}")).collect())
}

#[derive(Debug, Clone, Default)]
enum Hand {
    #[default]
    Resting,
    Out,
    Settling(f64),
    Listening(f64, Vec<(f64, f32)>),
}

#[derive(Debug, Clone, Default)]
pub struct Stick {
    hand: Hand,
    /// Veces que se ha soltado y se ha podido escuchar.
    pub releases: usize,
    /// Lo más lejos del centro que se ha quedado solo.
    pub worst: f32,
}

impl Stick {
    fn feed(&mut self, t: f64, r: f32) {
        self.hand = match std::mem::take(&mut self.hand) {
            _ if r >= OUT => Hand::Out,
            Hand::Resting => Hand::Resting,
            Hand::Out if r < HELD => Hand::Settling(t),
            Hand::Out => Hand::Out,
            Hand::Settling(_) if r >= HELD => Hand::Out,
            Hand::Settling(s) if t - s >= SETTLE => Hand::Listening(t, vec![(t, r)]),
            Hand::Settling(s) => Hand::Settling(s),
            // Lo han vuelto a coger: esta vez no vale.
            Hand::Listening(..) if r >= HELD => Hand::Resting,
            Hand::Listening(s, mut heard) => {
                heard.push((t, r));
                if t - s < LISTEN {
                    Hand::Listening(s, heard)
                } else {
                    self.worst = heard.iter().filter(|h| h.0 <= t - TAIL).fold(self.worst, |m, h| m.max(h.1));
                    self.releases += 1;
                    Hand::Resting
                }
            }
        };
    }

    pub fn listening(&self) -> bool {
        matches!(self.hand, Hand::Settling(_) | Hand::Listening(..))
    }
}

/// La prueba: primero quieto en la mesa y luego moviendo y soltando cada joystick.
#[derive(Debug, Clone, Default)]
pub struct Test {
    still_from: Option<f64>,
    still_worst: [f32; 2],
    /// Parte del rato quieto que ya ha pasado (0–1).
    pub still: f32,
    pub sticks: [Stick; 2],
}

impl Test {
    pub fn feed(&mut self, t: f64, pos: [Pos; 2]) {
        let r = pos.map(radius);
        if self.still < 1.0 {
            // Si lo tocan, se empieza a contar otra vez.
            if r.iter().any(|r| *r >= HELD) {
                *self = Test::default();
                return;
            }
            let from = *self.still_from.get_or_insert(t);
            for (w, r) in self.still_worst.iter_mut().zip(r) {
                *w = w.max(r);
            }
            self.still = (((t - from) / STILL) as f32).min(1.0);
            if self.still >= 1.0 {
                for (s, w) in self.sticks.iter_mut().zip(self.still_worst) {
                    s.worst = w;
                }
            }
            return;
        }
        for (s, r) in self.sticks.iter_mut().zip(r) {
            if s.releases < RELEASES {
                s.feed(t, r);
            }
        }
    }

    /// Lo peor de cada joystick, cuando ya se han soltado los dos las veces que hacen falta.
    pub fn result(&self) -> Option<[f32; 2]> {
        self.sticks.iter().all(|s| s.releases >= RELEASES).then(|| [self.sticks[0].worst, self.sticks[1].worst])
    }
}

/// Lo que comparten la ventana y el hilo que escucha.
pub struct Live {
    /// Dónde están ahora; `None` sin mando.
    pub pos: Option<[Pos; 2]>,
    pub test: Option<Test>,
    /// Qué mando es.
    pub serial: Option<String>,
    /// La última vez que la ventana los ha enseñado: si deja de hacerlo, se deja de escuchar.
    pub shown: Instant,
    running: bool,
}

impl Default for Live {
    fn default() -> Self {
        Live { pos: None, test: None, serial: None, shown: Instant::now(), running: false }
    }
}

fn is_pad(i: &HidInfo) -> bool {
    i.vid == 0x054C && matches!(i.pid, 0x09CC | 0x05C4) && i.usage_page == 0x0001 && i.usage == 0x0005
}

/// Escucha el mando mientras la ventana lo esté enseñando. Hay que llamarlo en cada fotograma.
pub fn watch(live: &Arc<Mutex<Live>>, dry_run: bool) {
    {
        let mut l = live.lock().unwrap();
        l.shown = Instant::now();
        if std::mem::replace(&mut l.running, true) {
            return;
        }
    }
    let live = live.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        // La prueba no se puede seguir a medias con otro reloj.
        live.lock().unwrap().test = None;
        let mut pad = None;
        let mut buf = [0u8; 78];
        loop {
            {
                let mut l = live.lock().unwrap();
                if l.shown.elapsed() > Duration::from_secs(1) {
                    (l.pos, l.test, l.running) = (None, None, false);
                    return;
                }
            }
            if pad.is_none() {
                pad = enumerate_hid().iter().find(|i| is_pad(i)).and_then(|i| open_hid(i, dry_run).ok());
                let id = pad.as_mut().and_then(|p| p.get_feature(0x12, 16).or_else(|_| p.get_feature(0x81, 7)).ok());
                live.lock().unwrap().serial = id.as_deref().and_then(serial);
            }
            let n = match pad.as_mut() {
                Some(p) => p.read_timeout(&mut buf, 250).unwrap_or(0),
                None => {
                    std::thread::sleep(Duration::from_millis(500));
                    0
                }
            };
            let mut l = live.lock().unwrap();
            if n == 0 {
                // El mando manda informes sin parar: si calla, ya no está.
                (l.pos, l.test, pad) = (None, None, None);
            } else if let Some(pos) = parse(&buf[..n]) {
                l.pos = Some(pos);
                if let Some(t) = &mut l.test {
                    t.feed(start.elapsed().as_secs_f64(), pos);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 0.004;

    /// Mantiene los joysticks en un sitio durante un rato.
    fn hold(test: &mut Test, t: &mut f64, secs: f64, l: f32, r: f32) {
        for _ in 0..(secs / DT) as usize {
            *t += DT;
            test.feed(*t, [[l, 0.0], [0.0, r]]);
        }
    }

    #[test]
    fn reads_both_sticks_by_cable_and_bluetooth() {
        let p = parse(&[0x01, 128, 255, 0, 137]).unwrap();
        assert!(p[0][0].abs() < 0.005 && p[0][1] == 1.0 && p[1][0] == -1.0);
        assert!((p[1][1] - 0.0745).abs() < 0.001);
        assert_eq!(parse(&[0x11, 0xC0, 0, 128, 255, 0, 137]), Some(p));
        assert_eq!(parse(&[0x01, 1, 2]), None);
        assert_eq!(parse(&[0x05, 1, 2, 3, 4]), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn finds_the_drift_that_only_shows_after_a_release() {
        let (mut test, mut t) = (Test::default(), 0.0);
        hold(&mut test, &mut t, STILL + 0.1, 0.02, 0.05);
        assert_eq!(test.still, 1.0);
        for i in 0..RELEASES {
            assert!(test.result().is_none());
            hold(&mut test, &mut t, 0.3, 1.0, -1.0);
            // Solo una de las veces se queda lejos.
            hold(&mut test, &mut t, 2.0, 0.03, if i == 3 { 0.18 } else { 0.05 });
        }
        let [l, r] = test.result().unwrap();
        assert!((l - 0.03).abs() < 1e-4 && (r - 0.18).abs() < 1e-4);
    }

    #[test]
    fn a_hand_is_not_drift() {
        let (mut test, mut t) = (Test::default(), 0.0);
        hold(&mut test, &mut t, 3.0, 0.02, 0.02);
        hold(&mut test, &mut t, 0.1, 0.5, 0.02);
        assert_eq!(test.still, 0.0, "si se toca, se vuelve a empezar");
        hold(&mut test, &mut t, STILL + 0.1, 0.02, 0.02);
        hold(&mut test, &mut t, 0.3, 1.0, 0.02);
        hold(&mut test, &mut t, 0.9, 0.02, 0.02);
        hold(&mut test, &mut t, 0.3, 0.5, 0.02);
        assert_eq!(test.sticks[0].releases, 0, "se ha cogido antes de tiempo");
        // Vuelve a cogerlo justo al acabar: eso último no cuenta.
        hold(&mut test, &mut t, 0.3, 1.0, 0.02);
        hold(&mut test, &mut t, SETTLE + LISTEN - 0.1, 0.02, 0.02);
        hold(&mut test, &mut t, 0.2, 0.3, 0.02);
        assert_eq!(test.sticks[0].releases, 1);
        assert!(test.sticks[0].worst < 0.03);
        assert_eq!(test.sticks[1].releases, 0);
    }

    #[test]
    fn the_dead_zone_covers_the_drift() {
        assert_eq!([0.0, 0.03, 0.065, 0.09, 0.2, HELD].map(dead_zone), [3, 8, 13, 17, 33, 50]);
    }

    #[test]
    fn the_serial_is_the_one_steam_uses() {
        assert_eq!(serial(&[0x12, 0x56, 0x34, 0x12, 0xCD, 0xAB, 0x00, 8]).as_deref(), Some("00abcd123456"));
        assert_eq!(serial(&[0x12, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(serial(&[0x12, 1]), None);
    }
}
