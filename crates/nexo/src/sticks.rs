//! Joysticks del mando: se ven en directo y se mide cuánta zona muerta necesitan para que no haya drift.

use super::*;
use hub_devices::conflict::{ProcessList, SystemProcesses};
use hub_devices::sticks::{self, dead_zone, radius, Pos, RELEASES};
use hub_system::steam;
use std::time::{Duration, Instant};

const H: f32 = 272.0;
const DIAL: f32 = 74.0;

/// En qué punto está la prueba.
enum Step {
    NoPad,
    Idle,
    Still(f32),
    Release([usize; 2]),
    Done([f32; 2]),
}

/// Cómo está el mando, según lo que más se va solo.
fn verdict(worst: f32) -> &'static str {
    match worst {
        w if w < 0.05 => "Casi no se va",
        w if w < 0.12 => "Se va un poco",
        w if w < 0.22 => "Se va bastante",
        _ => "Muy gastado: conviene limpiarlo o cambiarlo",
    }
}

/// Lo peor de las pruebas de antes y de esta, en milésimas: el drift va y viene.
fn worst_of(before: &[u16], now: [f32; 2]) -> Vec<u16> {
    now.iter().enumerate().map(|(i, w)| ((w * 1000.0).ceil() as u16).max(before.get(i).copied().unwrap_or(0))).collect()
}

/// ¿Lo que ignora Steam tapa lo que se va cada joystick?
fn covered(zones: [f32; 2], worst: [f32; 2]) -> bool {
    zones.iter().zip(worst).all(|(z, w)| z * 100.0 >= dead_zone(w) as f32)
}

impl Nexo {
    fn dial(&self, p: &egui::Painter, c: Pos2, name: &str, pos: Option<Pos>, worst: Option<f32>, turn: Option<f32>) {
        let t = &self.t;
        p.circle_filled(c, DIAL, black(0.28));
        p.circle_stroke(c, DIAL, Stroke::new(1.0, white(0.10)));
        for d in [Vec2::new(DIAL, 0.0), Vec2::new(0.0, DIAL)] {
            p.line_segment([c - d, c + d], Stroke::new(1.0, white(0.05)));
        }
        if let Some(w) = worst {
            let r = dead_zone(w) as f32 / 100.0 * DIAL;
            p.circle_filled(c, r, t.ok.gamma_multiply(0.20));
            p.circle_stroke(c, r, Stroke::new(1.0, t.ok.gamma_multiply(0.8)));
        }
        // Lo que lleva hecho de la prueba, alrededor.
        if let Some(k) = turn.filter(|k| *k > 0.0) {
            let n = (64.0 * k).ceil() as usize;
            let pts = (0..=n).map(|i| {
                let a = (i as f32 / n as f32 * k - 0.25) * std::f32::consts::TAU;
                c + Vec2::angled(a) * (DIAL + 5.0)
            });
            p.add(egui::Shape::line(pts.collect(), Stroke::new(3.0, white(0.85))));
        }
        if let Some(q) = pos {
            // El mando manda un cuadrado; aquí no se sale del círculo.
            let v = Vec2::new(q[0], q[1]);
            p.circle_filled(c + v / v.length().max(1.0) * DIAL, 5.0, t.t1);
        }
        w::text(p, Pos2::new(c.x, c.y + DIAL + 22.0), Align2::CENTER_CENTER, name, 13.0, W::Semi, t.t1);
        let now = pos.map_or("—".into(), |q| format!("A un {:.0} % del centro", radius(q).min(1.0) * 100.0));
        w::text(p, Pos2::new(c.x, c.y + DIAL + 40.0), Align2::CENTER_CENTER, now, 12.0, W::Regular, t.t2);
    }

    pub(super) fn sticks_card(&mut self, ui: &mut egui::Ui, c: Rect) -> f32 {
        let (p, t) = (ui.painter().clone(), self.t.clone());
        let pad = t.pad;
        let r = Rect::from_min_size(c.min, Vec2::new(c.width(), H));
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_PAD, "Joysticks");
        let pin = self.pin_sticks.clone();
        if pin.is_none() {
            sticks::watch(&self.sticks, self.dry_run);
        }
        let (mut pos, test, serial) = {
            let l = self.sticks.lock().unwrap();
            (l.pos, l.test.clone(), l.serial.clone())
        };
        if let Some(res) = test.as_ref().and_then(|t| t.result()) {
            self.sticks.lock().unwrap().test = None;
            self.cfg.sticks = worst_of(&self.cfg.sticks, res);
            self.save_config();
        }
        let saved = match self.cfg.sticks[..] {
            [l, r] => Some([f32::from(l) / 1000.0, f32::from(r) / 1000.0]),
            _ => None,
        };
        if pin.as_deref().is_some_and(|v| v != "sin") {
            pos = Some([[-0.05, 0.02], [0.07, 0.04]]);
        }
        let step = match (&test, saved) {
            _ if pin.is_some() => match pin.as_deref().unwrap_or_default() {
                "quieto" => Step::Still(0.6),
                "soltar" => Step::Release([4, 2]),
                "hecho" | "puesto" => Step::Done([0.055, 0.065]),
                "sin" => Step::NoPad,
                _ => Step::Idle,
            },
            _ if pos.is_none() => Step::NoPad,
            (Some(t), _) if t.result().is_none() && t.still < 1.0 => Step::Still(t.still),
            (Some(t), _) if t.result().is_none() => Step::Release([t.sticks[0].releases, t.sticks[1].releases]),
            (_, Some(s)) => Step::Done(s),
            _ => Step::Idle,
        };
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(if pos.is_some() { 16 } else { 300 }));

        let shown = if let Step::Done(s) = step { Some(s) } else { None };
        let cy = r.top() + pad + 36.0 + DIAL + 4.0;
        for (i, name) in ["Izquierdo", "Derecho"].into_iter().enumerate() {
            let cx = r.left() + pad + DIAL + 8.0 + i as f32 * (2.0 * DIAL + 44.0);
            let turn = if let Step::Release(n) = step { Some(n[i] as f32 / RELEASES as f32) } else { None };
            self.dial(&p, Pos2::new(cx, cy), name, pos.map(|q| q[i]), shown.map(|s| s[i]), turn);
        }

        let x = r.left() + pad + 4.0 * DIAL + 44.0 + 52.0;
        let width = r.right() - pad - x;
        let top = r.top() + pad + 34.0;
        let by = r.bottom() - pad - 15.0;
        let head = |s: &str| w::text_fit(&p, Pos2::new(x, top + 10.0), Align2::LEFT_CENTER, s, width, 15.0, W::Semi, t.t1);
        let body = |y: f32, s: &str| w::text_wrap(&p, Pos2::new(x, y), s, width, 13.0, t.t2).bottom();
        let (mut start, mut stop, mut put) = (false, false, None);
        match step {
            Step::NoPad => {
                head("Conecta el mando");
                body(top + 30.0, "Enchúfalo con el cable y pulsa el botón PS. Aquí verás los dos joysticks en directo.");
            }
            Step::Idle => {
                head("¿Se mueve solo?");
                body(top + 30.0, "La prueba dura menos de un minuto: mide hasta dónde se va cada joystick al soltarlo y te dice qué zona muerta necesita. No cambia nada en el mando.");
                start = w::button(ui, &t, Pos2::new(x, by), false, None, "Empezar la prueba", Id::unique("joy-empezar"), Btn::Strong, true);
            }
            Step::Still(k) => {
                head("1 de 2 · Deja el mando quieto");
                let y = body(top + 30.0, "Ponlo en la mesa y no toques los joysticks unos segundos.");
                w::bar(&p, Rect::from_min_size(Pos2::new(x, y + 18.0), Vec2::new(width.min(320.0), 6.0)), k);
                stop = w::button(ui, &t, Pos2::new(x, by), false, None, "Cancelar", Id::unique("joy-cancelar"), Btn::Plain, true);
            }
            Step::Release(n) => {
                head("2 de 2 · Mueve y suelta");
                let y = body(top + 30.0, "Lleva un joystick hasta el borde y suéltalo de golpe. Espera un par de segundos y repite, cada vez hacia un lado distinto.") + 22.0;
                for (i, name) in ["Izquierdo", "Derecho"].into_iter().enumerate() {
                    let (s, col) = if n[i] >= RELEASES { ("Listo".to_string(), t.ok) } else { (format!("{} de {RELEASES}", n[i]), t.t1) };
                    let y = y + i as f32 * 24.0;
                    w::text(&p, Pos2::new(x, y), Align2::LEFT_CENTER, name, 13.0, W::Regular, t.t2);
                    w::text(&p, Pos2::new(x + 90.0, y), Align2::LEFT_CENTER, s, 13.0, W::Semi, col);
                    if test.as_ref().is_some_and(|t| t.sticks[i].listening()) {
                        w::text(&p, Pos2::new(x + 150.0, y), Align2::LEFT_CENTER, "No lo toques…", 13.0, W::Regular, t.warn);
                    }
                }
                stop = w::button(ui, &t, Pos2::new(x, by), false, None, "Cancelar", Id::unique("joy-cancelar"), Btn::Plain, true);
            }
            Step::Done(s) => {
                head("Zona muerta que necesita");
                for (i, name) in ["Izquierdo", "Derecho"].into_iter().enumerate() {
                    let y = top + 42.0 + i as f32 * 26.0;
                    w::text(&p, Pos2::new(x, y), Align2::LEFT_CENTER, name, 13.0, W::Regular, t.t2);
                    w::text(&p, Pos2::new(x + 80.0, y), Align2::LEFT_CENTER, format!("{} %", dead_zone(s[i])), 17.0, W::Semi, t.ok);
                    w::text_fit(&p, Pos2::new(x + 140.0, y), Align2::LEFT_CENTER, verdict(s[i]), width - 140.0, 13.0, W::Regular, t.t2);
                }
                let zones = match pin.as_deref() {
                    Some("hecho") => Some([0.125; 2]),
                    Some(_) => Some([0.16; 2]),
                    None => self.zones_in_steam(serial.as_deref()),
                };
                let mut bx = x;
                let text = match zones {
                    Some(z) if covered(z, s) => "Steam ya lo tapa en todo lo que abras desde él. Los juegos de Epic y los sueltos también valen: añádelos a Steam y ábrelos desde allí.",
                    Some(_) => {
                        if w::button(ui, &t, Pos2::new(bx, by), false, None, "Ponerlo en Steam", Id::unique("joy-steam"), Btn::Strong, true) {
                            put = Some(s);
                        }
                        bx += w::button_width(&p, None, "Ponerlo en Steam") + 8.0;
                        "Steam ignora ahora menos que eso. Nexo lo deja puesto y vale para todo lo que abras desde Steam, también los juegos de Epic o sueltos que añadas allí."
                    }
                    None => "Pon ese número en la zona muerta del juego. Para que Nexo lo ponga en Steam, abre Steam una vez con el mando conectado.",
                };
                body(top + 92.0, text);
                if zones.is_some() {
                    if w::button(ui, &t, Pos2::new(bx, by), false, Some(w::I_ADD), "Añadir juego", Id::unique("joy-juego"), Btn::Plain, true) {
                        self.open(system::STEAM_ADD);
                    }
                    bx += w::button_width(&p, Some(w::I_ADD), "Añadir juego") + 8.0;
                }
                start = w::button(ui, &t, Pos2::new(bx, by), false, None, "Repetir la prueba", Id::unique("joy-empezar"), Btn::Plain, true);
                bx += w::button_width(&p, None, "Repetir la prueba") + 8.0;
                if w::button(ui, &t, Pos2::new(bx, by), false, None, "Olvidar", Id::unique("joy-olvidar"), Btn::Plain, true) {
                    self.cfg.sticks.clear();
                    self.save_config();
                }
            }
        }
        if let (Some(worst), Some(serial)) = (put, serial) {
            self.put_in_steam(&serial, worst);
        }
        if start || stop {
            self.sticks.lock().unwrap().test = start.then(Default::default);
        }
        r.bottom()
    }

    /// Lo que ignora Steam en ese mando. Se vuelve a mirar cada par de segundos.
    fn zones_in_steam(&mut self, serial: Option<&str>) -> Option<[f32; 2]> {
        let serial = serial?;
        if let Some((id, at, z)) = &self.steam_zones {
            if id == serial && at.elapsed() < Duration::from_secs(2) {
                return *z;
            }
        }
        let z = steam::zones(serial);
        self.steam_zones = Some((serial.into(), Instant::now(), z));
        z
    }

    fn put_in_steam(&mut self, serial: &str, worst: [f32; 2]) {
        if self.dry_run {
            return self.say("Modo de prueba: no se ha cambiado nada");
        }
        // Abierto, Steam volvería a escribir lo suyo encima.
        if SystemProcesses.running().iter().any(|p| p.eq_ignore_ascii_case("steam.exe")) {
            return self.say("Cierra Steam del todo, también junto al reloj, y vuelve a pulsar");
        }
        let files = steam::folder().map_or(vec![], |d| steam::files(&d, serial));
        match steam::apply(&files, worst.map(|w| steam::value(dead_zone(w))), &self.dir) {
            Ok(()) => self.say("Puesto. Steam lo usará la próxima vez que lo abras"),
            Err(e) => self.say(format!("No se ha podido poner en Steam: {e}")),
        }
        self.steam_zones = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_worst_of_every_test() {
        assert_eq!(worst_of(&[], [0.055, 0.065]), [55, 65]);
        assert_eq!(worst_of(&[55, 90], [0.06, 0.065]), [60, 90]);
    }

    #[test]
    fn steam_has_to_cover_both_sticks() {
        assert!(covered([0.125, 0.125], [0.05, 0.06]));
        assert!(!covered([0.125, 0.125], [0.05, 0.065]));
        assert!(covered([0.125, 0.14], [0.05, 0.065]));
        // Lo que escribe Nexo siempre basta, salvo que el joystick esté para tirar.
        for w in [0.0, 0.05, 0.09, 0.12, 0.2, 0.35] {
            let v = steam::value(dead_zone(w));
            let z = if v < 0 { steam::DEFAULT } else { v } as f32 / 32767.0;
            assert!(covered([z; 2], [w; 2]), "{w}");
        }
    }
}
