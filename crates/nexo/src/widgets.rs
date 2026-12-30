//! Piezas pequeñas pintadas a mano: cristal, interruptores, botones, etiquetas, deslizadores.
//! Todas reciben un rectángulo exacto: la colocación la decide la página, en una rejilla.

use crate::glass;
use crate::theme::{black, font, white, Theme, INK, W};
use eframe::egui::{
    self, text::LayoutJob, text::TextFormat, text::TextWrapping, Align2, Color32, CursorIcon, Id, Painter, Pos2, Rect,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};

/// Dibujos propios, que no están en la letra de iconos: ventilador y soporte de la gráfica.
pub const I_FAN: &str = "ventilador";
pub const I_HOLDER: &str = "soporte";
pub const I_HOME: &str = "\u{E80F}";
pub const I_BULB: &str = "\u{EA80}";
pub const I_DEVICES: &str = "\u{E772}";
pub const I_UPDATE: &str = "\u{E895}";
pub const I_PEOPLE: &str = "\u{E716}";
pub const I_GEAR: &str = "\u{E713}";
pub const I_LINK: &str = "\u{E71B}";
pub const I_MOUSE: &str = "\u{E962}";
pub const I_PAD: &str = "\u{E7FC}";
pub const I_HEAD: &str = "\u{E7F6}";
pub const I_MONITOR: &str = "\u{E7F4}";
pub const I_CHIP: &str = "\u{E950}";
pub const I_CPU: &str = "\u{E9F5}";
pub const I_DRIVE: &str = "\u{EDA2}";
pub const I_BATTERY: &str = "\u{E83F}";
pub const I_KEYBOARD: &str = "\u{E765}";
pub const I_THERMO: &str = "\u{E9CA}";
pub const I_OPEN: &str = "\u{E8A7}";
pub const I_ADD: &str = "\u{E710}";
pub const I_EDIT: &str = "\u{E70F}";
pub const I_DELETE: &str = "\u{E74D}";
pub const I_LOCK: &str = "\u{E72E}";
pub const I_ROCKET: &str = "\u{E7B5}";
pub const I_POWER: &str = "\u{E7E8}";
pub const I_CLOSE: &str = "\u{E8BB}";
pub const I_CHECK: &str = "\u{E73E}";

/// Tarjeta de cristal. `lift` (0..1) la ilumina.
pub fn card(p: &Painter, t: &Theme, rect: Rect, lift: f32) {
    glass::glass(p, t, rect, t.r, lift, 1.0);
}

/// Borde de selección por dentro.
pub fn selected_ring(p: &Painter, t: &Theme, rect: Rect, radius: f32) {
    p.rect_stroke(rect.shrink(0.5), radius, Stroke::new(1.5, white(0.5)), StrokeKind::Inside);
    let _ = t;
}

/// Bloque interior suave (lo que en la web era `.tile`).
pub fn tile(p: &Painter, rect: Rect, radius: f32) {
    p.rect_filled(rect, radius, white(0.05));
    p.rect_stroke(rect, radius, Stroke::new(1.0, white(0.06)), StrokeKind::Inside);
}

pub fn text(p: &Painter, pos: Pos2, align: Align2, s: impl ToString, size: f32, w: W, c: Color32) -> Rect {
    p.text(pos, align, s, font(size, w), c)
}

/// Texto en una línea cortado con «…» si no cabe en `max_w`. Devuelve su rectángulo.
pub fn text_fit(p: &Painter, pos: Pos2, align: Align2, s: &str, max_w: f32, size: f32, w: W, c: Color32) -> Rect {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat::simple(font(size, w), c));
    job.wrap = TextWrapping { max_width: max_w.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = p.layout_job(job);
    let r = align.anchor_size(pos, g.size());
    p.galley(r.min, g, c);
    r
}

/// Texto en varias líneas dentro de `max_w`.
pub fn text_wrap(p: &Painter, pos: Pos2, s: &str, max_w: f32, size: f32, c: Color32) -> Rect {
    let g = p.layout(s.to_string(), font(size, W::Regular), c, max_w);
    let r = Rect::from_min_size(pos, g.size());
    p.galley(pos, g, c);
    r
}

pub fn text_width(p: &Painter, s: &str, size: f32, w: W) -> f32 {
    p.layout_no_wrap(s.to_string(), font(size, w), Color32::WHITE).size().x
}

/// Cabecera de tarjeta: icono + título (24 px de alto). Devuelve el rectángulo del título.
pub fn card_head(p: &Painter, t: &Theme, pos: Pos2, icon: &str, title: &str) -> Rect {
    let y = pos.y + 12.0;
    text(p, Pos2::new(pos.x + 8.0, y), Align2::CENTER_CENTER, icon, 15.0, W::Icon, t.t2);
    text(p, Pos2::new(pos.x + 24.0, y), Align2::LEFT_CENTER, title, 14.0, W::Semi, t.t1)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    Warn,
    Ok,
}

pub fn tag_width(p: &Painter, s: &str, icon: Option<&str>) -> f32 {
    text_width(p, s, 11.0, W::Regular) + 16.0 + if icon.is_some() { 15.0 } else { 0.0 }
}

/// Etiqueta pequeña de 22 px. `pos` es su borde derecho si `right`, si no el izquierdo; centrada en `pos.y`.
pub fn tag(p: &Painter, t: &Theme, pos: Pos2, right: bool, s: &str, icon: Option<&str>, tone: Tone) -> Rect {
    let w = tag_width(p, s, icon);
    let x = if right { pos.x - w } else { pos.x };
    let r = Rect::from_min_size(Pos2::new(x, pos.y - 11.0), Vec2::new(w, 22.0));
    let (bg, fg) = match tone {
        Tone::Plain => (white(0.08), t.t2),
        Tone::Warn => (t.warn.gamma_multiply(0.16), t.warn),
        Tone::Ok => (t.ok.gamma_multiply(0.14), t.ok),
    };
    p.rect_filled(r, 7.0, bg);
    let mut tx = r.left() + 8.0;
    if let Some(i) = icon {
        text(p, Pos2::new(tx + 5.0, r.center().y), Align2::CENTER_CENTER, i, 10.0, W::Icon, fg);
        tx += 15.0;
    }
    text(p, Pos2::new(tx, r.center().y), Align2::LEFT_CENTER, s, 11.0, W::Regular, fg);
    r
}

/// Interruptor de 40×22. Devuelve `true` si se ha pulsado.
pub fn switch(ui: &Ui, t: &Theme, pos: Pos2, on: bool, id: Id, enabled: bool) -> bool {
    let r = Rect::from_min_size(pos, Vec2::new(40.0, 22.0));
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    let k = ui.ctx().animate_bool_with_time(id, on, t.anim);
    let p = ui.painter();
    let mut bg = white(0.16).lerp_to_gamma(white(0.94), k);
    if !enabled {
        bg = bg.gamma_multiply(0.5);
    }
    p.rect_filled(r, 11.0, bg);
    let c = Pos2::new(egui::lerp(r.left() + 11.0..=r.right() - 11.0, k), r.center().y);
    p.circle_filled(c + Vec2::new(0.0, 1.0), 8.0, black(0.3));
    p.circle_filled(c, 8.0, if !enabled { white(0.6) } else { Color32::WHITE.lerp_to_gamma(INK, k) });
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

/// Control segmentado. Si `equal`, los botones reparten el ancho; si no, cada uno mide su texto.
/// `cols` > 0 los pone en rejilla de esas columnas. Devuelve el pulsado.
pub fn seg(ui: &Ui, t: &Theme, rect: Rect, labels: &[&str], sel: Option<usize>, id: Id, cols: usize, enabled: &[bool]) -> Option<usize> {
    let p = ui.painter();
    p.rect_filled(rect, 12.0, white(0.06));
    p.rect_stroke(rect, 12.0, Stroke::new(1.0, white(0.06)), StrokeKind::Inside);
    let inner = rect.shrink(4.0);
    let n = labels.len().max(1);
    let cols = if cols == 0 { n } else { cols };
    let rows = n.div_ceil(cols);
    let bh = (inner.height() - 4.0 * (rows - 1) as f32) / rows as f32;
    let bw = (inner.width() - 4.0 * (cols - 1) as f32) / cols as f32;
    let mut out = None;
    for (i, l) in labels.iter().enumerate() {
        let (c, r) = (i % cols, i / cols);
        let b = Rect::from_min_size(Pos2::new(inner.left() + c as f32 * (bw + 4.0), inner.top() + r as f32 * (bh + 4.0)), Vec2::new(bw, bh));
        let en = enabled.get(i).copied().unwrap_or(true);
        let resp = ui.interact(b, id.with(i), if en { Sense::click() } else { Sense::hover() });
        let on = sel == Some(i);
        if on {
            p.rect_filled(b, 8.0, white(0.94));
        } else if en && resp.hovered() {
            p.rect_filled(b, 8.0, white(0.05));
        }
        let c = if !en { t.t3.gamma_multiply(0.6) } else if on { INK } else { t.t2 };
        text_fit(p, b.center(), Align2::CENTER_CENTER, l, bw - 8.0, 13.0, W::Regular, c);
        if en && resp.clicked() {
            out = Some(i);
        }
        if en && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }
    out
}

pub fn button_width(p: &Painter, icon: Option<&str>, label: &str) -> f32 {
    text_width(p, label, 12.0, W::Regular) + 24.0 + if icon.is_some() { 18.0 } else { 0.0 }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Plain,
    /// Relleno con el acento.
    Strong,
}

/// Botón de 30 px de alto. `pos` es su borde derecho si `right`. Devuelve si se ha pulsado.
pub fn button(ui: &Ui, t: &Theme, pos: Pos2, right: bool, icon: Option<&str>, label: &str, id: Id, kind: Btn, enabled: bool) -> bool {
    let p = ui.painter();
    let w = button_width(p, icon, label);
    let x = if right { pos.x - w } else { pos.x };
    let r = Rect::from_min_size(Pos2::new(x, pos.y - 15.0), Vec2::new(w, 30.0));
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    let hover = enabled && resp.hovered();
    let (bg, fg) = match kind {
        Btn::Plain => (white(if hover { 0.12 } else { 0.07 }), t.t1),
        Btn::Strong => (white(if hover { 1.0 } else { 0.9 }), INK),
    };
    let (bg, fg) = if enabled { (bg, fg) } else { (bg.gamma_multiply(0.5), t.t3) };
    p.rect_filled(r, 9.0, bg);
    if kind == Btn::Plain {
        p.rect_stroke(r, 9.0, Stroke::new(1.0, white(0.08)), StrokeKind::Inside);
    }
    let mut tx = r.left() + 12.0;
    if let Some(i) = icon {
        text(p, Pos2::new(tx + 6.0, r.center().y), Align2::CENTER_CENTER, i, 12.0, W::Icon, fg);
        tx += 18.0;
    }
    text(p, Pos2::new(tx, r.center().y), Align2::LEFT_CENTER, label, 12.0, W::Regular, fg);
    if hover {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

/// Botón cuadrado de solo icono (28 px).
pub fn icon_button(ui: &Ui, t: &Theme, center: Pos2, icon: &str, id: Id) -> bool {
    let r = Rect::from_center_size(center, Vec2::splat(28.0));
    let resp = ui.interact(r, id, Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 8.0, if resp.hovered() { white(0.16) } else { black(0.35) });
    text(p, r.center(), Align2::CENTER_CENTER, icon, 12.0, W::Icon, t.t1);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Deslizador: pista de 6 px y tirador de 18. Devuelve el valor nuevo mientras se arrastra.
pub fn slider(ui: &Ui, rect: Rect, value: f32, min: f32, max: f32, step: f32, id: Id, enabled: bool) -> Option<f32> {
    let resp = ui.interact(rect.expand2(Vec2::new(9.0, 6.0)), id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let p = ui.painter();
    let k = if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 6.0));
    p.rect_filled(track, 3.0, white(0.10));
    let fill_to = track.left() + track.width() * k;
    p.rect_filled(Rect::from_min_max(track.min, Pos2::new(fill_to, track.max.y)), 3.0, white(if enabled { 0.75 } else { 0.3 }));
    let knob = Pos2::new(fill_to, track.center().y);
    p.circle_filled(knob + Vec2::new(0.0, 2.0), 9.0, black(0.35));
    p.circle_filled(knob, 9.0, if enabled { Color32::WHITE } else { white(0.5) });
    if enabled && (resp.hovered() || resp.dragged()) {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let pos = resp.interact_pointer_pos()?;
    if !(resp.dragged() || resp.clicked() || resp.drag_started()) {
        return None;
    }
    let k = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
    let mut v = min + k * (max - min);
    if step > 0.0 {
        v = min + ((v - min) / step).round() * step;
    }
    let v = v.clamp(min, max);
    (v != value).then_some(v)
}

/// Fila de muestras de color redondas. Devuelve la pulsada.
pub fn swatches(ui: &Ui, start: Pos2, size: f32, gap: f32, colors: &[Color32], id: Id) -> Option<usize> {
    let mut out = None;
    for (i, c) in colors.iter().enumerate() {
        let center = Pos2::new(start.x + size / 2.0 + i as f32 * (size + gap), start.y);
        let r = Rect::from_center_size(center, Vec2::splat(size));
        let resp = ui.interact(r, id.with(i), Sense::click());
        let grow = ui.ctx().animate_bool_with_time(id.with(("h", i)), resp.hovered(), 0.12);
        let rad = size / 2.0 * (1.0 + 0.12 * grow);
        let p = ui.painter();
        p.circle_filled(center, rad, *c);
        p.circle_stroke(center, rad - 0.5, Stroke::new(1.0, white(0.25)));
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            out = Some(i);
        }
    }
    out
}

/// Barra fina de progreso (6 px).
pub fn bar(p: &Painter, rect: Rect, k: f32) {
    p.rect_filled(rect, 3.0, white(0.08));
    let w = rect.width() * k.clamp(0.0, 1.0);
    if w > 0.5 {
        p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w.max(6.0), rect.height())), 3.0, white(0.85));
    }
}

/// Línea separadora horizontal.
pub fn hline(p: &Painter, t: &Theme, x: std::ops::RangeInclusive<f32>, y: f32) {
    p.line_segment([Pos2::new(*x.start(), y), Pos2::new(*x.end(), y)], Stroke::new(1.0, t.line));
}

/// Fila de lista (44 px): icono en cuadrado, texto y valor a la derecha.
pub fn row(p: &Painter, t: &Theme, rect: Rect, icon: &str, label: &str, value: &str, value_color: Color32, first: bool) {
    if !first {
        hline(p, t, rect.left()..=rect.right(), rect.top());
    }
    let ic = Rect::from_min_size(Pos2::new(rect.left(), rect.center().y - 14.0), Vec2::splat(28.0));
    p.rect_filled(ic, 8.0, white(0.06));
    text(p, ic.center(), Align2::CENTER_CENTER, icon, 13.0, W::Icon, t.t2);
    let vw = text(p, Pos2::new(rect.right(), rect.center().y), Align2::RIGHT_CENTER, value, 13.0, W::Regular, value_color).width();
    text_fit(p, Pos2::new(ic.right() + 12.0, rect.center().y), Align2::LEFT_CENTER, label, rect.width() - 52.0 - vw, 13.0, W::Regular, t.t1);
}

/// Deslizador que no manda nada hasta que se suelta: mientras se arrastra solo mueve el pomo.
/// Devuelve `(valor que se enseña, valor nuevo al soltar)`.
#[allow(clippy::too_many_arguments)]
pub fn slider_commit(ui: &Ui, rect: Rect, value: f32, min: f32, max: f32, step: f32, id: Id, enabled: bool) -> (f32, Option<f32>) {
    let mem = id.with("arrastre");
    let mut drag: Option<f32> = ui.ctx().data(|d| d.get_temp(mem));
    if let Some(v) = slider(ui, rect, drag.unwrap_or(value), min, max, step, id, enabled) {
        drag = Some(v);
    }
    let Some(v) = drag else { return (value, None) };
    if ui.input(|i| i.pointer.primary_down()) {
        ui.ctx().data_mut(|d| d.insert_temp(mem, v));
        return (v, None);
    }
    ui.ctx().data_mut(|d| d.remove::<f32>(mem));
    (v, (v != value).then_some(v))
}

