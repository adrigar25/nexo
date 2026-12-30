//! Los efectos de luz en la ventana: nombre, dibujo de cada uno y la galería para elegirlos.

use super::{Modal, Nexo};
use crate::theme::{black, rgb32, white, W};
use crate::widgets as w;
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};
use hub_core::{Effect, Lighting};
use std::f32::consts::{PI, TAU};

/// Efecto, nombre y qué hace. Primero los que usan el color elegido.
pub const FX: [(Effect, &str, &str); 16] = [
    (Effect::Static, "Fijo", "Tu color, quieto"),
    (Effect::Breathing, "Respirar", "Tu color sube y baja"),
    (Effect::Heartbeat, "Latido", "Dos golpes y pausa"),
    (Effect::Candle, "Vela", "Tu color parpadea"),
    (Effect::Stars, "Estrellas", "Brillos sobre tu color"),
    (Effect::Chase, "Recorrido", "De pieza en pieza, en orden"),
    (Effect::ColorCycle, "Arcoíris", "Todos los colores"),
    (Effect::Wave, "Ola", "Cada color entra en orden"),
    (Effect::Aurora, "Aurora", "Verdes y violetas"),
    (Effect::Fire, "Fuego", "Llamas que van avanzando"),
    (Effect::Ocean, "Océano", "Azules que avanzan en orden"),
    (Effect::Sunset, "Atardecer", "Naranja, rosa y violeta"),
    (Effect::Neon, "Neón", "Rosa y cian, en orden"),
    (Effect::Storm, "Tormenta", "Noche con relámpagos"),
    (Effect::Party, "Fiesta", "Colores vivos a saltos"),
    (Effect::Off, "Apagado", "Sin luz"),
];
const COLS: usize = 4;

pub fn name(e: Effect) -> &'static str {
    FX.iter().find(|f| f.0 == e).map_or("Fijo", |f| f.1)
}

/// Dibujo de un efecto, a línea, dentro de `r`.
pub fn icon(p: &Painter, r: Rect, e: Effect, c: Color32) {
    let s = r.width().min(r.height()) / 24.0;
    let o = r.center() - Vec2::splat(12.0 * s);
    let at = |x: f32, y: f32| Pos2::new(o.x + x * s, o.y + y * s);
    let st = Stroke::new((1.7 * s).max(1.2), c);
    let line = |pts: Vec<Pos2>| {
        p.add(Shape::line(pts, st));
    };
    let closed = |pts: Vec<Pos2>| {
        p.add(Shape::closed_line(pts, st));
    };
    let arc = |x: f32, y: f32, rad: f32, a: f32, b: f32| (0..=24).map(|i| a + (b - a) * i as f32 / 24.0).map(|k| at(x + rad * k.cos(), y + rad * k.sin())).collect::<Vec<_>>();
    let wave = |y: f32, amp: f32| (0..=30).map(|i| i as f32 / 30.0).map(|k| at(3.0 + 18.0 * k, y + amp * (k * TAU * 1.5).sin())).collect::<Vec<_>>();
    // Curva suave entre puntos de control (Bézier de tercer grado encadenadas).
    let curve = |from: (f32, f32), parts: &[[(f32, f32); 3]]| {
        let mut out = vec![at(from.0, from.1)];
        let mut a = from;
        for [b, c, d] in parts {
            for i in 1..=12 {
                let t = i as f32 / 12.0;
                let u = 1.0 - t;
                let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                out.push(at(f(a.0, b.0, c.0, d.0), f(a.1, b.1, c.1, d.1)));
            }
            a = *d;
        }
        out
    };
    let star = |x: f32, y: f32, big: f32| {
        let pts = (0..8).map(|i| (i as f32 * PI / 4.0, if i % 2 == 0 { big } else { big * 0.3 })).map(|(a, l)| at(x + l * a.sin(), y - l * a.cos())).collect();
        closed(pts);
    };
    match e {
        Effect::Static => {
            p.circle_stroke(at(12.0, 12.0), 4.2 * s, st);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                line(vec![at(12.0 + 7.2 * a.cos(), 12.0 + 7.2 * a.sin()), at(12.0 + 9.8 * a.cos(), 12.0 + 9.8 * a.sin())]);
            }
        }
        Effect::Breathing => {
            p.circle_filled(at(12.0, 12.0), 2.6 * s, c);
            p.circle_stroke(at(12.0, 12.0), 5.8 * s, Stroke::new(st.width, c.gamma_multiply(0.75)));
            p.circle_stroke(at(12.0, 12.0), 9.4 * s, Stroke::new(st.width, c.gamma_multiply(0.4)));
        }
        Effect::Heartbeat => closed(curve((12.0, 20.0), &[[(4.0, 14.5), (2.5, 11.0), (2.8, 8.4)], [(3.2, 3.6), (9.6, 2.8), (12.0, 7.4)], [(14.4, 2.8), (20.8, 3.6), (21.2, 8.4)], [(21.5, 11.0), (20.0, 14.5), (12.0, 20.0)]])),
        Effect::Candle => {
            closed(vec![at(8.5, 12.5), at(15.5, 12.5), at(15.5, 21.0), at(8.5, 21.0)]);
            closed(curve((12.0, 2.5), &[[(14.6, 5.4), (14.6, 9.3), (12.0, 9.3)], [(9.4, 9.3), (9.4, 5.4), (12.0, 2.5)]]));
        }
        Effect::Stars => {
            star(10.0, 13.5, 7.5);
            star(18.5, 5.5, 3.4);
        }
        Effect::Chase => {
            for (i, x) in [4.0, 9.0, 14.2, 19.6].into_iter().enumerate() {
                p.circle_filled(at(x, 12.0), (1.2 + 0.65 * i as f32) * s, c.gamma_multiply(0.35 + 0.216 * i as f32));
            }
        }
        Effect::ColorCycle => {
            for rad in [9.5, 6.3, 3.1] {
                line(arc(12.0, 17.0, rad, PI, TAU));
            }
        }
        Effect::Wave => {
            for y in [8.5, 15.5] {
                line(wave(y, 2.6));
            }
        }
        Effect::Aurora => {
            for (x, top) in [(5.0, 7.0), (10.0, 3.5), (15.0, 6.0), (20.0, 4.0)] {
                line((0..=16).map(|i| i as f32 / 16.0).map(|k| at(x + 1.3 * (k * TAU).sin(), top + (20.5 - top) * k)).collect());
            }
        }
        Effect::Fire => {
            closed(curve((12.5, 2.5), &[[(13.0, 7.0), (19.0, 9.0), (19.0, 14.5)], [(19.0, 18.8), (16.0, 21.5), (12.0, 21.5)], [(8.0, 21.5), (5.0, 18.8), (5.0, 14.8)], [(5.0, 12.0), (6.6, 10.4), (7.6, 8.6)], [(8.6, 10.0), (9.0, 10.8), (9.6, 11.2)], [(11.4, 8.6), (11.8, 5.6), (12.5, 2.5)]]));
        }
        Effect::Ocean => {
            closed(curve((12.0, 2.8), &[[(15.4, 7.2), (18.6, 10.8), (18.6, 14.8)], [(18.6, 18.6), (15.6, 21.4), (12.0, 21.4)], [(8.4, 21.4), (5.4, 18.6), (5.4, 14.8)], [(5.4, 10.8), (8.6, 7.2), (12.0, 2.8)]]));
            line(arc(12.0, 14.8, 3.4, PI * 0.5, PI));
        }
        Effect::Sunset => {
            line(arc(12.0, 15.5, 5.0, PI, TAU));
            line(vec![at(2.5, 15.5), at(21.5, 15.5)]);
            line(vec![at(6.5, 19.5), at(17.5, 19.5)]);
            for a in [1.25f32, 1.5, 1.75] {
                let a = a * PI;
                line(vec![at(12.0 + 8.0 * a.cos(), 15.5 + 8.0 * a.sin()), at(12.0 + 10.6 * a.cos(), 15.5 + 10.6 * a.sin())]);
            }
        }
        Effect::Neon => {
            p.circle_stroke(at(8.8, 12.0), 5.9 * s, st);
            p.circle_stroke(at(15.2, 12.0), 5.9 * s, st);
        }
        Effect::Storm => closed(vec![at(13.5, 2.5), at(5.0, 13.5), at(11.0, 13.5), at(10.0, 21.5), at(19.0, 9.8), at(12.6, 9.8)]),
        Effect::Party => {
            closed(vec![at(3.5, 20.5), at(8.0, 9.0), at(15.0, 16.0)]);
            line(curve((12.0, 9.5), &[[(14.0, 7.8), (12.4, 5.6), (14.2, 3.2)]]));
            line(curve((15.0, 12.5), &[[(16.8, 10.4), (18.8, 12.2), (21.0, 10.6)]]));
            for (x, y) in [(18.6, 5.4), (8.8, 4.2), (19.4, 16.4)] {
                p.circle_filled(at(x, y), 1.2 * s, c);
            }
        }
        Effect::Off => {
            line(arc(12.0, 13.0, 8.0, -PI * 0.3, PI * 1.3));
            line(vec![at(12.0, 3.0), at(12.0, 12.0)]);
        }
    }
}

/// Banda con el efecto en marcha: de izquierda a derecha, los aparatos.
fn strip(p: &Painter, r: Rect, colors: &[Color32]) {
    let n = colors.len() - 1;
    let mut m = Mesh::default();
    for (i, c) in colors.iter().enumerate() {
        let x = r.left() + r.width() * i as f32 / n as f32;
        m.colored_vertex(Pos2::new(x, r.top()), *c);
        m.colored_vertex(Pos2::new(x, r.bottom()), *c);
        if i > 0 {
            let k = 2 * i as u32;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(Shape::mesh(m));
    // Extremos redondos.
    p.circle_filled(r.left_center(), r.height() / 2.0, colors[0]);
    p.circle_filled(r.right_center(), r.height() / 2.0, colors[n]);
}

impl Nexo {
    /// Cómo se ve ahora mismo `e` con la luz elegida, repartido en `n` sitios.
    fn fx_colors(&self, e: Effect, l: Lighting, n: usize) -> Vec<Color32> {
        if e == Effect::Off {
            return vec![Color32::from_rgb(0x32, 0x32, 0x39); n];
        }
        let l = Lighting { effect: e, ..l };
        // Una pizca más allá, para no caer en el turno de la barra, que va a oscuras.
        (0..n).map(|i| rgb32(self.player.frame(&l, i as f32 / n as f32 + 1e-4).unwrap_or(l).color)).collect()
    }

    /// Icono de un efecto sobre un cuadro teñido de su color.
    fn fx_badge(&self, p: &Painter, r: Rect, e: Effect, l: Lighting) {
        let c = self.fx_colors(e, l, 1)[0];
        if e != Effect::Off {
            p.add(egui::epaint::RectShape::filled(r.shrink(3.0), 12.0, c.gamma_multiply(0.45)).with_blur_width(14.0));
        }
        p.rect_filled(r, 11.0, Color32::from_rgb(0x1B, 0x1B, 0x21));
        p.rect_filled(r, 11.0, c.gamma_multiply(0.42));
        icon(p, r.shrink(r.width() * 0.22), e, Color32::WHITE);
    }

    /// El efecto puesto, en el panel de Iluminación: al pulsarlo se abre la galería.
    pub fn fx_button(&mut self, ui: &egui::Ui, r: Rect, cur: Lighting) {
        let (p, t) = (ui.painter().clone(), self.t.clone());
        self.animating = true;
        self.player.advance(ui.input(|i| i.time));
        let resp = ui.interact(r, Id::unique("efecto"), Sense::click());
        let k = ui.ctx().animate_bool_with_time(Id::unique("efecto-h"), resp.hovered(), 0.14);
        p.rect_filled(r, 14.0, white(0.05 + 0.05 * k));
        let b = Rect::from_min_size(Pos2::new(r.left() + 10.0, r.center().y - 20.0), Vec2::splat(40.0));
        self.fx_badge(&p, b, cur.effect, cur);
        w::text(&p, Pos2::new(b.right() + 12.0, r.center().y - 9.0), Align2::LEFT_CENTER, name(cur.effect), 14.0, W::Semi, t.t1);
        w::text(&p, Pos2::new(b.right() + 12.0, r.center().y + 10.0), Align2::LEFT_CENTER, "Cambiar efecto", 12.0, W::Regular, t.t2);
        w::text(&p, Pos2::new(r.right() - 14.0 + 2.0 * k, r.center().y - 1.0), Align2::CENTER_CENTER, "›", 18.0, W::Regular, t.t2);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.modal = Some(Modal::Effects);
        }
    }

    /// Galería de efectos: se prueban al momento y se cierra al pulsar fuera.
    pub fn fx_gallery(&mut self, ui: &mut egui::Ui, r: Rect) {
        let (p, t) = (ui.painter().clone(), self.t.clone());
        self.animating = true;
        self.player.advance(ui.input(|i| i.time));
        let back = ui.interact(r, Id::unique("fx-fondo"), Sense::click());
        p.rect_filled(r, 0.0, black(0.5));
        let (gap, pad) = (10.0, 26.0);
        let size = Vec2::new((r.width() - 80.0).min(860.0), 24.0 * 2.0 + 58.0 + 4.0 * 112.0 + 3.0 * gap + 34.0);
        let card = Rect::from_center_size(r.center(), size);
        ui.interact(card, Id::unique("fx-panel"), Sense::click());
        p.rect_filled(card, 22.0, Color32::from_rgb(0x15, 0x15, 0x1A));
        let cur = self.current();
        w::text(&p, Pos2::new(card.left() + pad, card.top() + 34.0), Align2::LEFT_CENTER, "Efectos", 20.0, W::Display, t.t1);
        let who = self.sel_name().unwrap_or_else(|| self.sel.map_or("Todos los sincronizados", super::part_name).into());
        w::text(&p, Pos2::new(card.left() + pad, card.top() + 58.0), Align2::LEFT_CENTER, who, 12.0, W::Regular, t.t2);
        let done = w::button(ui, &t, Pos2::new(card.right() - pad, card.top() + 42.0), true, None, "Listo", Id::unique("fx-listo"), w::Btn::Strong, true);
        let snap = self.sel.and_then(|q| self.snap(q.device_id())).map(|d| d.effects);
        let bw = (card.width() - 2.0 * pad - gap * (COLS - 1) as f32) / COLS as f32;
        for (i, (e, label, about)) in FX.into_iter().enumerate() {
            let b = Rect::from_min_size(Pos2::new(card.left() + pad + (i % COLS) as f32 * (bw + gap), card.top() + 82.0 + (i / COLS) as f32 * (112.0 + gap)), Vec2::new(bw, 112.0));
            let can = snap.is_none_or(|s| s.is_empty() || s.contains(&e));
            let resp = ui.interact(b, Id::unique(("fx", i)), if can { Sense::click() } else { Sense::hover() });
            let on = cur.effect == e;
            let h = ui.ctx().animate_bool_with_time(Id::unique(("fx-h", i)), can && resp.hovered(), 0.14);
            let s = ui.ctx().animate_bool_with_time(Id::unique(("fx-s", i)), on, 0.18);
            let mut q = p.clone();
            if !can {
                q.multiply_opacity(0.35);
            }
            q.rect_filled(b, 16.0, white(0.035 + 0.045 * h + 0.07 * s));
            if s > 0.0 {
                q.rect_stroke(b, 16.0, Stroke::new(1.6, white(0.8 * s)), StrokeKind::Inside);
            }
            let badge = Rect::from_min_size(b.min + Vec2::new(14.0, 14.0), Vec2::splat(42.0));
            self.fx_badge(&q, badge, e, cur);
            let x = badge.right() + 12.0;
            w::text_fit(&q, Pos2::new(x, badge.center().y), Align2::LEFT_CENTER, label, b.right() - 8.0 - x, 15.0, W::Semi, t.t1);
            w::text_fit(&q, Pos2::new(b.left() + 14.0, b.bottom() - 36.0), Align2::LEFT_CENTER, about, bw - 24.0, 12.0, W::Regular, t.t2);
            let sr = Rect::from_min_max(Pos2::new(b.left() + 17.0, b.bottom() - 19.0), Pos2::new(b.right() - 17.0, b.bottom() - 13.0));
            strip(&q, sr, &self.fx_colors(e, cur, 24));
            if can && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
                let mut l = cur;
                l.effect = e;
                if e != Effect::Off && l.brightness == 0 {
                    l.brightness = 80;
                }
                self.edit(l);
            }
        }
        let note = match self.sel {
            Some(_) if snap.is_some_and(|s| !s.is_empty() && !s.contains(&Effect::Wave)) => "Este aparato se anima solo y no sabe hacer los demás.",
            _ => "El teclado se anima solo: en los que no sabe hacer, pone el más parecido.",
        };
        w::text(&p, Pos2::new(card.left() + pad, card.bottom() - 26.0), Align2::LEFT_CENTER, note, 12.0, W::Regular, t.t3);
        if done || back.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.modal = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_is_in_the_gallery_once() {
        for e in Effect::ALL {
            assert_eq!(FX.iter().filter(|f| f.0 == *e).count(), 1, "{e:?}");
        }
        assert_eq!(FX.len(), Effect::ALL.len());
    }
}
