//! La curva de la bomba y los ventiladores: puntos que se arrastran arriba y abajo.

use super::*;
use hub_devices::cooling::{Curve, FLOOR, POINTS, TEMPS};
use hub_devices::lianli::CURVE;

const PUMP: Color32 = Color32::from_rgb(0x5A, 0xB8, 0xFF);
const FAN: Color32 = Color32::from_rgb(0xFF, 0xB4, 0x54);
const LOW: f32 = 30.0;

/// Sitio de una temperatura y un % en el dibujo.
fn place(g: Rect, t: f32, v: f32) -> Pos2 {
    let (a, b) = (TEMPS[0], TEMPS[POINTS]);
    Pos2::new(g.left() + g.width() * ((t - a) / (b - a)).clamp(0.0, 1.0), g.bottom() - g.height() * ((v - LOW) / (100.0 - LOW)).clamp(0.0, 1.0))
}

/// El punto que se puede mover más cerca de `x`, y el % que toca a esa altura.
fn grab(g: Rect, at: Pos2) -> (usize, u8) {
    let k = ((at.x - g.left()) / g.width()).clamp(0.0, 1.0) * POINTS as f32;
    let v = LOW + (100.0 - LOW) * ((g.bottom() - at.y) / g.height()).clamp(0.0, 1.0);
    ((k.round() as usize).min(POINTS - 1), v.round() as u8)
}

impl Nexo {
    /// La curva guardada en el perfil, o la de fábrica.
    pub(super) fn curve(&self) -> Curve {
        let saved = self.store.active_profile().and_then(|p| p.settings.get(Part::Aio.device_id())).and_then(|s| s.get(CURVE));
        match saved {
            Some(SettingValue::Choice(s)) => Curve::parse(s).unwrap_or_default(),
            _ => Curve::default(),
        }
    }

    fn save_curve(&mut self, c: Curve) {
        self.set_setting(&DeviceId(Part::Aio.device_id().into()), CURVE, SettingValue::Choice(c.text()));
    }

    pub(super) fn curve_card(&mut self, ui: &mut egui::Ui, c: Rect, free: bool, temp: Option<f32>) -> f32 {
        let (p, t) = (ui.painter().clone(), self.t.clone());
        let pad = t.pad;
        let r = Rect::from_min_size(c.min, Vec2::new(c.width(), 2.0 * pad + 402.0));
        w::card(&p, &t, r, 0.0);
        w::text(&p, Pos2::new(r.left() + pad, r.top() + pad + 16.0), Align2::LEFT_CENTER, "Tu curva", 14.0, W::Semi, t.t1);
        let seg = Rect::from_min_size(Pos2::new(r.center().x - 130.0, r.top() + pad - 2.0), Vec2::new(260.0, 36.0));
        if let Some(i) = w::seg(ui, &t, seg, &["Bomba", "Ventiladores"], Some(self.curve_fan as usize), Id::unique("curva-cual"), 0, &[]) {
            self.curve_fan = i == 1;
        }
        let mut curve = self.curve_draft.unwrap_or_else(|| self.curve());
        if w::button(ui, &t, Pos2::new(r.right() - pad, r.top() + pad + 16.0), true, None, "Volver a la de fábrica", Id::unique("curva-fabrica"), w::Btn::Plain, free && curve != Curve::default()) {
            curve = Curve::default();
            self.curve_draft = None;
            self.save_curve(curve);
        }
        let g = Rect::from_min_max(Pos2::new(r.left() + pad + 52.0, r.top() + pad + 66.0), Pos2::new(r.right() - pad - 22.0, r.bottom() - pad - 66.0));
        // Rejilla.
        for v in [40, 60, 80, 100] {
            let y = place(g, 30.0, v as f32).y;
            p.line_segment([Pos2::new(g.left(), y), Pos2::new(g.right(), y)], Stroke::new(1.0, white(0.06)));
            w::text(&p, Pos2::new(g.left() - 16.0, y), Align2::RIGHT_CENTER, format!("{v} %"), 11.0, W::Regular, t.t3);
        }
        for v in TEMPS {
            w::text(&p, Pos2::new(place(g, v, 0.0).x, g.bottom() + 18.0), Align2::CENTER_CENTER, format!("{v:.0} °C"), 11.0, W::Regular, t.t3);
        }
        // Arrastrar: el punto se elige al empezar y no se suelta aunque el ratón se vaya a los lados.
        let resp = ui.interact(g.expand2(Vec2::new(20.0, 14.0)), Id::unique("curva"), if free { Sense::click_and_drag() } else { Sense::hover() });
        let key = Id::unique("curva-punto");
        let mut held: Option<usize> = ui.ctx().data(|d| d.get_temp(key));
        if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.drag_started() || resp.clicked()) {
            let (near, v) = grab(g, at);
            let i = *held.get_or_insert(near);
            curve.set(self.curve_fan, i, v);
            self.curve_draft = Some(curve);
            ui.ctx().data_mut(|d| d.insert_temp(key, i));
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            held = None;
            ui.ctx().data_mut(|d| d.remove::<usize>(key));
            // Solo se manda al soltar: cada cambio se guarda en la refrigeración.
            if let Some(done) = self.curve_draft.take() {
                if done != self.curve() {
                    self.save_curve(done);
                }
            }
        }
        let hover = held.or(resp.hover_pos().filter(|_| free).map(|at| grab(g, at).0));
        if hover.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        // Las dos líneas; la que no se edita, detrás y más floja.
        for fan in [!self.curve_fan, self.curve_fan] {
            let front = fan == self.curve_fan;
            let col = if fan { FAN } else { PUMP };
            let ink = if front { col } else { col.gamma_multiply(0.35) };
            let vals = curve.line(fan);
            let pts: Vec<Pos2> = (0..TEMPS.len()).map(|i| place(g, TEMPS[i], vals.get(i).map_or(100.0, |v| *v as f32))).collect();
            if front {
                let mut m = Mesh::default();
                for (i, q) in pts.iter().enumerate() {
                    m.colored_vertex(*q, col.gamma_multiply(0.20));
                    m.colored_vertex(Pos2::new(q.x, g.bottom()), col.gamma_multiply(0.02));
                    if i > 0 {
                        let k = 2 * i as u32;
                        m.add_triangle(k - 2, k - 1, k);
                        m.add_triangle(k - 1, k, k + 1);
                    }
                }
                p.add(Shape::mesh(m));
            }
            p.add(Shape::line(pts.clone(), Stroke::new(if front { 2.5 } else { 1.8 }, ink)));
            if !front {
                continue;
            }
            for (i, q) in pts.iter().enumerate() {
                if i == POINTS {
                    // El último no se mueve.
                    w::text(&p, *q + Vec2::new(0.0, -16.0), Align2::CENTER_CENTER, w::I_LOCK, 11.0, W::Icon, t.t3);
                    p.circle_filled(*q, 4.0, ink);
                    continue;
                }
                let on = hover == Some(i);
                let k = ui.ctx().animate_bool_with_time(Id::unique(("curva-p", i)), on, 0.12);
                p.circle_filled(*q, 11.0 + 5.0 * k, col.gamma_multiply(0.18));
                p.circle_filled(*q, 6.5 + 1.5 * k, Color32::WHITE);
                p.circle_filled(*q, 3.5 + k, col);
                w::text(&p, *q + Vec2::new(0.0, -22.0 - 3.0 * k), Align2::CENTER_CENTER, format!("{} %", vals[i]), 12.0, W::Semi, if on { t.t1 } else { t.t2 });
            }
        }
        // Dónde está ahora.
        if let Some(v) = temp {
            let x = place(g, v, 0.0).x;
            p.extend(Shape::dashed_line(&[Pos2::new(x, g.top() - 4.0), Pos2::new(x, g.bottom())], Stroke::new(1.2, white(0.4)), 4.0, 4.0));
            let label = format!("Ahora {v:.0} °C");
            let half = w::text_width(&p, &label, 11.0, W::Semi) / 2.0 + 8.0;
            let lx = x.clamp(g.left() + half - 20.0, g.right() - half + 20.0);
            let tag = Rect::from_center_size(Pos2::new(lx, g.bottom() - 14.0), Vec2::new(2.0 * half, 20.0));
            p.rect_filled(tag, 7.0, Color32::from_rgb(0x2C, 0x2C, 0x34));
            w::text(&p, tag.center(), Align2::CENTER_CENTER, label, 11.0, W::Semi, t.t1);
        }
        let foot = format!("Arrastra los puntos arriba o abajo. Por seguridad, la bomba no baja del {} % ni los ventiladores del {} %, y a 90 °C todo va al 100 %.", FLOOR.0, FLOOR.1);
        w::text_wrap(&p, Pos2::new(r.left() + pad, r.bottom() - pad - 26.0), &foot, r.width() - 2.0 * pad, 12.0, t.t2);
        r.bottom()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_grabs_the_point_under_it() {
        let g = Rect::from_min_size(Pos2::new(50.0, 20.0), Vec2::new(600.0, 200.0));
        for i in 0..POINTS {
            for v in [40u8, 65, 100] {
                assert_eq!(grab(g, place(g, TEMPS[i], v as f32)), (i, v));
            }
        }
        assert_eq!(grab(g, Pos2::new(9999.0, -50.0)), (POINTS - 1, 100), "el último no se mueve");
    }
}
