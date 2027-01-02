//! Pantalla propia de cada aparato: cabecera con su foto, sus datos y sus ajustes por pestañas.

use super::*;
use crate::keymap;
use hub_core::remap;
use hub_devices::ozone::{led_of, LED_KEYS};
use std::collections::BTreeSet;

/// Ancho del panel de la derecha en las pestañas con dibujo.
const SIDE: f32 = 262.0;
/// Alto mínimo de la ficha de arriba.
const HERO: f32 = 196.0;
/// Columnas de datos dentro de la ficha.
const FACT_COLS: usize = 3;

/// Lo que se puede poner en una tecla o botón con un toque.
const ACTIONS: [(&str, &str); 8] = [
    ("\u{E711}", ""),
    ("\u{E74F}", "VolumeMute"),
    ("\u{E993}", "VolumeDown"),
    ("\u{E995}", "VolumeUp"),
    ("\u{E768}", "PlayPause"),
    ("\u{E893}", "NextTrack"),
    ("\u{E892}", "PrevTrack"),
    ("\u{E71A}", "Stop"),
];

/// Botones del ratón señalados en la foto: id (vacío = no se puede cambiar), nombre, punto de la
/// foto (en fracciones) y si el rótulo va a la izquierda.
const BUTTONS: [(&str, &str, (f32, f32), bool); 5] = [
    ("", "Clic izquierdo", (0.27, 0.27), true),
    ("Mouse5", "Lateral adelante", (0.04, 0.385), true),
    ("Mouse4", "Lateral atrás", (0.055, 0.54), true),
    ("MouseMiddle", "Rueda (clic)", (0.50, 0.20), false),
    ("", "Clic derecho", (0.74, 0.30), false),
];

/// Aspecto de una tecla del mapa.
#[derive(Default)]
struct Cap {
    fill: Option<Color32>,
    faint: Option<Color32>,
    ring: bool,
    dot: bool,
    off: bool,
}

fn paint_caps(p: &egui::Painter, t: &Theme, map: Rect, over: Option<(f32, f32)>, look: impl Fn(u8) -> Cap) {
    let unit = map.width() / keymap::SIZE.0;
    for k in keymap::caps() {
        let kr = Rect::from_min_size(map.min + Vec2::new(k.x, k.y) * unit, Vec2::new(k.w, k.h) * unit).shrink(1.5);
        let c = look(k.led);
        let hover = !c.off && over.is_some_and(|o| o.0 >= k.x && o.0 < k.x + k.w && o.1 >= k.y && o.1 < k.y + k.h);
        p.rect_filled(kr, 6.0, black(0.45));
        match (c.fill, c.faint) {
            (Some(f), _) => p.rect_filled(kr, 6.0, f.gamma_multiply(0.42)),
            (_, Some(f)) => p.rect_filled(kr, 6.0, f.gamma_multiply(0.10)),
            _ => p.rect_filled(kr, 6.0, white(0.04)),
        };
        if hover {
            p.rect_filled(kr, 6.0, white(0.10));
        }
        let edge = if c.ring { Stroke::new(2.0, Color32::WHITE) } else { Stroke::new(1.0, c.fill.map_or(white(0.10), |f| f.gamma_multiply(0.8))) };
        p.rect_stroke(kr, 6.0, edge, egui::StrokeKind::Inside);
        let label = keymap::label(k.led);
        let size = if k.w > 1.0 || label.chars().count() < 3 { 11.0 } else { 9.5 };
        let ink = if c.off { t.t3 } else if c.fill.is_some() || c.ring || c.dot { Color32::WHITE } else { t.t2 };
        w::text_fit(p, kr.center(), Align2::CENTER_CENTER, label, kr.width() - 4.0, size, W::Regular, ink);
        if c.dot {
            p.circle_filled(Pos2::new(kr.right() - 6.0, kr.top() + 6.0), 2.5, t.ok);
        }
    }
}

/// Tecla del mapa en ese punto de la pantalla.
fn cap_at(map: Rect, pos: Pos2) -> Option<u8> {
    let unit = map.width() / keymap::SIZE.0;
    let (x, y) = ((pos.x - map.left()) / unit, (pos.y - map.top()) / unit);
    keymap::inside((x, y), (x + 0.001, y + 0.001)).first().copied()
}

/// Marco de las pestañas con dibujo: tarjeta, sitio del dibujo y columna de la derecha.
struct Frame {
    card: Rect,
    left: Rect,
    side: Rect,
}

fn frame(t: &Theme, c: Rect, h: f32) -> Frame {
    let card = Rect::from_min_size(c.min, Vec2::new(c.width(), h + 2.0 * t.pad));
    let inner = card.shrink(t.pad);
    let side = Rect::from_min_max(Pos2::new(inner.right() - SIDE, inner.top()), inner.max);
    let left = Rect::from_min_max(inner.min, Pos2::new(side.left() - 28.0, inner.bottom()));
    Frame { card, left, side }
}

impl Frame {
    fn paint(&self, p: &egui::Painter, t: &Theme) {
        w::card(p, t, self.card, 0.0);
        let x = self.side.left() - 14.0;
        p.line_segment([Pos2::new(x, self.side.top()), Pos2::new(x, self.side.bottom())], Stroke::new(1.0, white(0.06)));
    }
}

fn map_rect(left: Rect, top: f32) -> Rect {
    Rect::from_min_size(Pos2::new(left.left(), top), Vec2::new(left.width(), left.width() / keymap::SIZE.0 * keymap::SIZE.1))
}

impl Nexo {
    /// Pestañas de cada aparato; una sola no se enseña.
    fn device_tabs(part: Part) -> &'static [&'static str] {
        match part {
            Part::Kb => &["Color de las teclas", "Qué hace cada tecla", "Corregir color"],
            Part::Mouse => &["Botones", "DPI y frecuencia"],
            _ => &[],
        }
    }

    pub(super) fn device_screen(&mut self, ui: &mut egui::Ui, c: Rect, part: Part, now: f64) {
        let t = self.t.clone();
        // Se empieza más arriba: aquí la cabecera de la página es solo el botón de volver.
        let c = Rect::from_min_max(Pos2::new(c.left(), c.top() - 36.0), c.max);
        let off = self.scrolled(ui, c, self.keys_h);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(c));
        child.set_clip_rect(c.expand2(Vec2::new(30.0, 0.0)));
        let ui = &mut child;
        self.watch_capture(ui.ctx());
        let top = c.top() - off;
        let mut y = self.hero(ui, Rect::from_min_size(Pos2::new(c.left(), top), Vec2::new(c.width(), HERO)), part, now) + t.gap;
        let tabs = Self::device_tabs(part);
        if !tabs.is_empty() {
            let r = Rect::from_min_size(Pos2::new(c.left(), y), Vec2::new((tabs.len() as f32 * 180.0).min(c.width()), 40.0));
            if let Some(i) = w::seg(ui, &t, r, tabs, Some(self.device_tab), Id::unique("pestanas"), 0, &[]) {
                self.device_tab = i;
                self.capture = None;
            }
            y = r.bottom() + t.gap;
        }
        let body = Rect::from_min_size(Pos2::new(c.left(), y), Vec2::new(c.width(), 1.0));
        let bottom = match (part, self.device_tab) {
            (Part::Kb, 0) => self.paint_card(ui, body),
            (Part::Kb, 1) => self.key_actions(ui, body),
            (Part::Kb, _) => {
                let b = self.settings_card(ui, body, part);
                self.calib_card(ui, body.translate(Vec2::new(0.0, b + t.gap - y)))
            }
            (Part::Mouse, 0) => self.mouse_actions(ui, body),
            (Part::Aio, _) => self.cooling_card(ui, body),
            (Part::Ds4, _) => self.sticks_card(ui, body),
            _ => self.settings_card(ui, body, part),
        };
        self.keys_h = bottom - top;
    }

    /// Todo lo del aparato junto: nombre, estado, batería, datos y botones a la izquierda, y la foto
    /// en grande a la derecha. Crece lo que haga falta.
    fn hero(&mut self, ui: &mut egui::Ui, r: Rect, part: Part, now: f64) -> f32 {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let inf = info(part);
        let x = r.left() + 24.0;
        let tw = r.width() - 380.0 - 40.0;
        // Botones, de izquierda a derecha y con lo importante primero.
        let (ver, newer, upd) = self.version_of(part);
        let mut acts: Vec<(Option<&str>, String, Btn, u8)> = vec![];
        if let Some(app) = self.blocked_by(part) {
            if closable(app) {
                acts.push((Some(w::I_CLOSE), format!("Cerrar {}", short_app(app)), Btn::Strong, 0));
            }
            if startup_id_for(app).is_some() {
                acts.push((Some(w::I_ROCKET), "Quitar del inicio".into(), Btn::Plain, 1));
            }
        }
        let opt_in = OPT_IN.contains(&part.device_id()) && self.snap(part.device_id()).is_some();
        let on = config::allowed(&self.cfg.enabled, part.device_id());
        if opt_in {
            acts.push((None, if on { "Desactivar luces" } else { "Activar luces" }.into(), if on { Btn::Plain } else { Btn::Strong }, 2));
        }
        if upd.is_some() {
            acts.push((Some(w::I_UPDATE), "Actualizar".into(), if newer { Btn::Strong } else { Btn::Plain }, 3));
        }
        let app = inf.app.filter(|(_, tg)| show_app_button(*tg, upd.as_ref().map(|c| c.target)));
        if let Some((name, _)) = app {
            acts.push((Some(w::I_OPEN), name.into(), Btn::Plain, 4));
        }
        let widths: Vec<f32> = acts.iter().map(|a| w::button_width(&p, a.0, &a.1)).collect();
        let spots = app::flow(&widths, tw, 8.0);
        let lines = spots.last().map_or(0, |s| s.0);
        let battery = self.battery_of(part);
        let mut facts: Vec<_> = self.device_rows(part).into_iter().filter(|f| f.0 != "Batería").collect();
        facts.push(("Versión".into(), ver, if newer { t.warn } else { t.t1 }));
        let facts_y = 118.0 + if battery.is_some() { 50.0 } else { 0.0 };
        let facts_h = facts.len().div_ceil(FACT_COLS) as f32 * 50.0;
        let buttons_h = if acts.is_empty() { 0.0 } else { 12.0 + 30.0 + lines as f32 * 36.0 };
        let r = Rect::from_min_size(r.min, Vec2::new(r.width(), (facts_y + facts_h + buttons_h + 24.0).max(HERO)));
        w::card(&p, &t, r, 0.0);
        let photo = Rect::from_center_size(Pos2::new(r.right() - 202.0, r.center().y), Vec2::new(356.0, (r.height() - 24.0).min(270.0)));
        let lit = self.lit_for(part, now);
        if let Some(col) = lit.color {
            let halo = Rect::from_center_size(photo.center(), photo.size() * Vec2::new(0.6, 0.5));
            p.with_clip_rect(r.intersect(ui.clip_rect())).add(egui::epaint::RectShape::filled(halo, 40.0, col.gamma_multiply(0.30 * lit.a)).with_blur_width(80.0));
        }
        match self.photo_big(ui.ctx(), part) {
            Some(tex) => {
                let size = tex.resolution_vec2();
                let img = Rect::from_center_size(photo.center(), size * (photo.width() / size.x).min(photo.height() / size.y));
                if let (Part::Board, Some(hole)) = (part, self.board_hole) {
                    art::board_hole(&p, img, lit, hole);
                }
                p.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => art::draw(&p, part, photo, lit, 0.2),
        }
        w::text(&p, Pos2::new(x, r.top() + 30.0), Align2::LEFT_CENTER, inf.short, 13.0, W::Regular, t.t2);
        w::text_fit(&p, Pos2::new(x, r.top() + 56.0), Align2::LEFT_CENTER, inf.full, tw, 25.0, W::Display, t.t1);
        let mut tx = x;
        for (s, tone) in &self.device_tags(part) {
            tx = w::tag(&p, &t, Pos2::new(tx, r.top() + 90.0), false, s, None, *tone).right() + 6.0;
        }
        if let Some(v) = battery {
            let cy = r.top() + 134.0;
            crate::battery::draw(&p, Rect::from_min_size(Pos2::new(x, cy - 13.0), Vec2::new(54.0, 26.0)), v);
            let (_, low, note) = app::battery_look(v);
            let ink = if low { t.warn } else { t.t1 };
            let mut nx = x + 66.0;
            if let Some(v) = v {
                let txt = format!("{} %", v.pct);
                w::text(&p, Pos2::new(nx, cy), Align2::LEFT_CENTER, &txt, 20.0, W::Semi, ink);
                nx += w::text_width(&p, &txt, 20.0, W::Semi) + 10.0;
            }
            w::text(&p, Pos2::new(nx, cy + if v.is_some() { 1.0 } else { 0.0 }), Align2::LEFT_CENTER, note, 13.0, W::Regular, if low { t.warn } else { t.t2 });
        }
        let cw = tw / FACT_COLS as f32;
        for (i, (k, v, col)) in facts.iter().enumerate() {
            let fx = x + (i % FACT_COLS) as f32 * cw;
            let fy = r.top() + facts_y + (i / FACT_COLS) as f32 * 50.0;
            w::text_fit(&p, Pos2::new(fx, fy + 9.0), Align2::LEFT_CENTER, k, cw - 16.0, 12.0, W::Regular, t.t2);
            w::text_fit(&p, Pos2::new(fx, fy + 28.0), Align2::LEFT_CENTER, v, cw - 16.0, 14.0, W::Semi, *col);
        }
        let busy = self.shared.lock().unwrap().busy;
        for ((icon, label, kind, what), (row, dx)) in acts.iter().zip(&spots) {
            let pos = Pos2::new(x + dx, r.bottom() - 24.0 - 15.0 - (lines - row) as f32 * 36.0);
            if !w::button(ui, &t, pos, false, *icon, label, Id::unique(("ficha", part.device_id(), *what)), *kind, !(busy && *what < 2)) {
                continue;
            }
            match what {
                0 => {
                    let ctx = ui.ctx().clone();
                    self.close_official(&ctx, part);
                }
                1 => {
                    if let Some(id) = self.blocked_by(part).and_then(startup_id_for) {
                        self.modal = Some(Modal::StartupOff(vec![id]));
                    }
                }
                2 if on => {
                    self.cfg.enabled.remove(part.device_id());
                    self.save_config();
                }
                2 => self.modal = Some(Modal::Enable(part)),
                3 => {
                    if let Some(c) = &upd {
                        self.open(c.target);
                    }
                }
                _ => {
                    if let Some((_, target)) = app {
                        self.open(target);
                    }
                }
            }
        }
        r.bottom()
    }

    /// Elegir pulsando: se espera a que no haya nada pulsado y se toma lo primero que se pulse.
    fn watch_capture(&mut self, ctx: &egui::Context) {
        let Some(which) = self.capture else { return };
        ctx.request_repaint();
        let vks: Vec<u16> = if which == 2 { LED_KEYS.iter().map(|k| k.0).filter(|vk| *vk != 0).collect() } else { remap::keys().iter().map(|k| k.vk).collect() };
        match hub_system::remap::pressed(vks.into_iter()) {
            Some(vk) if self.capture_ready => {
                self.capture = None;
                match which {
                    2 => self.calib_key = led_of(vk),
                    1 => {
                        if let Some(k) = remap::by_vk(vk) {
                            self.assign(Some(k.id));
                        }
                    }
                    _ => self.remap_from = remap::by_vk(vk).map(|k| k.id),
                }
            }
            Some(_) => {}
            None => self.capture_ready = true,
        }
    }

    /// Pone lo que hace la tecla elegida; `None` la deja como venía.
    fn assign(&mut self, to: Option<&str>) {
        let Some(from) = self.remap_from else { return };
        self.capture = None;
        match to {
            Some(to) if to != from => {
                if remap::set(&mut self.cfg.remaps, from, to) {
                    self.save_config();
                    self.ensure_agent();
                }
            }
            _ => {
                self.cfg.remaps.retain(|r| r.from != from);
                self.save_config();
            }
        }
    }

    fn action_name(id: Option<&str>) -> String {
        match id {
            None => "Lo de siempre".into(),
            Some("") => "Nada".into(),
            Some(id) => remap::by_id(id).map_or(id, |k| k.label).to_string(),
        }
    }

    /// Alto del panel de acciones.
    const ACTIONS_H: f32 = 56.0 + 10.0 * 34.0;

    /// Panel de la derecha: qué debe hacer la tecla o botón elegido. Un toque y ya está puesto.
    fn action_panel(&mut self, ui: &mut egui::Ui, r: Rect, hint: &str) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let Some(from) = self.remap_from else {
            w::text(&p, Pos2::new(r.left(), r.top() + 12.0), Align2::LEFT_CENTER, "Qué debe hacer", 15.0, W::Semi, t.t1);
            w::text_wrap(&p, Pos2::new(r.left(), r.top() + 32.0), hint, r.width(), 12.0, t.t2);
            return;
        };
        let now = app::target_of(&self.cfg.remaps, from).map(str::to_string);
        let name = BUTTONS.iter().find(|b| b.0 == from).map_or_else(|| Self::action_name(Some(from)), |b| b.1.to_string());
        w::text_fit(&p, Pos2::new(r.left(), r.top() + 12.0), Align2::LEFT_CENTER, &name, r.width(), 15.0, W::Semi, t.t1);
        w::text_fit(&p, Pos2::new(r.left(), r.top() + 33.0), Align2::LEFT_CENTER, &format!("Ahora hace: {}", Self::action_name(now.as_deref())), r.width(), 12.0, W::Regular, t.t2);
        let mut y = r.top() + 56.0;
        let mut row = |icon: &str, label: &str, on: bool, key: &str| {
            let rr = Rect::from_min_size(Pos2::new(r.left(), y), Vec2::new(r.width(), 30.0));
            y += 34.0;
            let resp = ui.interact(rr, Id::unique(("accion", key)), Sense::click());
            let bg = if on { white(0.92) } else if resp.hovered() { white(0.10) } else { white(0.04) };
            p.rect_filled(rr, 8.0, bg);
            let ink = if on { Color32::from_rgb(0x14, 0x14, 0x18) } else { t.t1 };
            w::text(&p, Pos2::new(rr.left() + 18.0, rr.center().y), Align2::CENTER_CENTER, icon, 13.0, W::Icon, if on { ink } else { t.t2 });
            w::text_fit(&p, Pos2::new(rr.left() + 36.0, rr.center().y), Align2::LEFT_CENTER, label, rr.width() - 44.0, 13.0, W::Regular, ink);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            resp.clicked()
        };
        let mut pick: Option<Option<&str>> = None;
        let waiting = self.capture == Some(1);
        if row("\u{E7A7}", "Lo de siempre", now.is_none() && !waiting, "siempre") {
            pick = Some(None);
        }
        for (icon, id) in ACTIONS {
            if row(icon, &Self::action_name(Some(id)), now.as_deref() == Some(id) && !waiting, id) {
                pick = Some(Some(id));
            }
        }
        // Cualquier otra tecla.
        let other = now.as_deref().filter(|n| !ACTIONS.iter().any(|a| a.1 == *n)).map(|n| Self::action_name(Some(n)));
        let label = match (&other, waiting) {
            (_, true) => "Toca o pulsa la tecla…".to_string(),
            (Some(o), _) => format!("Tecla: {o}"),
            _ => "Otra tecla…".to_string(),
        };
        if row(w::I_KEYBOARD, &label, waiting || other.is_some(), "otra") {
            self.capture = if waiting { None } else { Some(1) };
            self.capture_ready = false;
        }
        if let Some(to) = pick {
            self.assign(to);
        }
    }

    /// Mapa para elegir una tecla (la que se cambia, o la que debe salir si se está eligiendo).
    fn pick_map(&mut self, ui: &mut egui::Ui, map: Rect) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let target = self.capture == Some(1);
        let resp = ui.interact(map, Id::unique("mapa-funciones"), Sense::click());
        let unit = map.width() / keymap::SIZE.0;
        let over = resp.hover_pos().map(|q| ((q.x - map.left()) / unit, (q.y - map.top()) / unit));
        let hit = resp.hover_pos().and_then(|q| cap_at(map, q)).and_then(keymap::remap_id);
        if hit.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let (from, remaps) = (self.remap_from, self.cfg.remaps.clone());
        paint_caps(&p, &t, map, over, |led| {
            let id = keymap::remap_id(led);
            Cap { ring: !target && id.is_some() && id == from, dot: id.is_some_and(|i| app::target_of(&remaps, i).is_some()), off: id.is_none(), ..Cap::default() }
        });
        if target {
            p.rect_stroke(map.expand(5.0), 10.0, Stroke::new(1.5, white(0.5)), egui::StrokeKind::Outside);
        }
        if resp.clicked() {
            if let Some(id) = resp.interact_pointer_pos().and_then(|q| cap_at(map, q)).and_then(keymap::remap_id) {
                if target {
                    self.assign(Some(id));
                } else {
                    self.remap_from = Some(id);
                    self.capture = None;
                }
            }
        }
    }

    /// Los cambios puestos, como fichas que se pueden tocar (elegir) o quitar.
    fn remap_chips(&mut self, ui: &mut egui::Ui, r: Rect, mouse: bool) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let list: Vec<(String, String)> = self.cfg.remaps.iter().filter(|m| m.from.starts_with("Mouse") == mouse).map(|m| {
            let (a, b) = app::remap_labels(m);
            (m.from.clone(), format!("{}  →  {b}", BUTTONS.iter().find(|x| x.0 == m.from).map_or(a.as_str(), |x| x.1)))
        }).collect();
        w::text(&p, Pos2::new(r.left(), r.top() + 8.0), Align2::LEFT_CENTER, if list.is_empty() { "Todavía no has cambiado ninguna tecla" } else { "Cambiadas" }, 12.0, W::Regular, t.t2);
        let widths: Vec<f32> = list.iter().map(|(_, s)| w::text_width(&p, s, 12.0, W::Regular) + 24.0 + 24.0).collect();
        for ((from, s), (width, (row, dx))) in list.iter().zip(widths.iter().zip(app::flow(&widths, r.width(), 6.0))) {
            let chip = Rect::from_min_size(Pos2::new(r.left() + dx, r.top() + 24.0 + row as f32 * 36.0), Vec2::new(*width, 30.0));
            let resp = ui.interact(chip, Id::unique(("cambio", from)), Sense::click());
            let sel = self.remap_from == Some(from.as_str());
            p.rect_filled(chip, 9.0, white(if resp.hovered() { 0.12 } else { 0.07 }));
            p.rect_stroke(chip, 9.0, Stroke::new(1.0, white(if sel { 0.6 } else { 0.08 })), egui::StrokeKind::Inside);
            w::text(&p, Pos2::new(chip.left() + 12.0, chip.center().y), Align2::LEFT_CENTER, s, 12.0, W::Regular, t.t1);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.remap_from = remap::by_id(from).map(|k| k.id);
                self.capture = None;
            }
            if w::icon_button(ui, &t, Pos2::new(chip.right() - 15.0, chip.center().y), w::I_CLOSE, Id::unique(("quitar-cambio", from))) {
                self.cfg.remaps.retain(|m| m.from != *from);
                self.save_config();
            }
        }
    }

    fn remap_note(&self, p: &egui::Painter, t: &Theme, r: Rect) {
        let (s, c) = if self.cfg.tray {
            ("Funciona mientras el icono de Nexo esté junto al reloj. Algún juego con antitrampas puede no hacer caso.", t.t3)
        } else {
            ("Los cambios están parados: activa el icono junto al reloj en Ajustes.", t.warn)
        };
        w::text_fit(p, Pos2::new(r.left(), r.bottom() - 6.0), Align2::LEFT_CENTER, s, r.width(), 12.0, W::Regular, c);
    }

    /// Pestaña «Qué hace cada tecla».
    fn key_actions(&mut self, ui: &mut egui::Ui, c: Rect) -> f32 {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let f = frame(&t, c, Self::ACTIONS_H);
        f.paint(&p, &t);
        let target = self.capture == Some(1);
        let head = if target { "Ahora toca la tecla que debe salir" } else { "Toca la tecla que quieres cambiar" };
        w::text(&p, Pos2::new(f.left.left(), f.left.top() + 12.0), Align2::LEFT_CENTER, head, 15.0, W::Semi, t.t1);
        let waiting = self.capture == Some(0);
        let label = if waiting { "Pulsa la tecla…" } else { "Elegir pulsándola" };
        if w::button(ui, &t, Pos2::new(f.left.right(), f.left.top() + 13.0), true, None, label, Id::unique("elegir-pulsando"), if waiting { Btn::Strong } else { Btn::Plain }, !target) {
            self.capture = if waiting { None } else { Some(0) };
            self.capture_ready = false;
        }
        let map = map_rect(f.left, f.left.top() + 44.0);
        self.pick_map(ui, map);
        self.remap_chips(ui, Rect::from_min_max(Pos2::new(f.left.left(), map.bottom() + 16.0), f.left.max), false);
        self.remap_note(&p, &t, f.left);
        self.action_panel(ui, f.side, "Elige una tecla en el dibujo y aquí saldrán las opciones.");
        f.card.bottom()
    }

    /// Pestaña «Botones» del ratón: la foto con cada botón señalado.
    fn mouse_actions(&mut self, ui: &mut egui::Ui, c: Rect) -> f32 {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let f = frame(&t, c, Self::ACTIONS_H);
        f.paint(&p, &t);
        let picking = self.capture == Some(1);
        let head = if picking { "Ahora toca la tecla que debe salir" } else { "Toca el botón que quieres cambiar" };
        w::text(&p, Pos2::new(f.left.left(), f.left.top() + 12.0), Align2::LEFT_CENTER, head, 15.0, W::Semi, t.t1);
        let area = Rect::from_min_max(Pos2::new(f.left.left(), f.left.top() + 36.0), Pos2::new(f.left.right(), f.left.bottom() - 26.0));
        if picking {
            let map = map_rect(f.left, area.top() + 30.0);
            self.pick_map(ui, map);
        } else {
            let mut img = Rect::from_center_size(area.center(), Vec2::new(area.height() * 0.5, area.height()));
            if let Some(tex) = self.photo_big(ui.ctx(), Part::Mouse) {
                let size = tex.resolution_vec2();
                img = Rect::from_center_size(area.center(), size * (area.height() / size.y));
                p.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            let (bw, bh) = (196.0, 50.0);
            let (mut l, mut rr) = (0, 0);
            for (id, name, (fx, fy), left) in BUTTONS {
                let i = if left { &mut l } else { &mut rr };
                let y = area.top() + 24.0 + *i as f32 * (bh + 22.0);
                *i += 1;
                let chip = Rect::from_min_size(Pos2::new(if left { area.left() } else { area.right() - bw }, y), Vec2::new(bw, bh));
                let can = !id.is_empty();
                let resp = ui.interact(chip, Id::unique(("boton", name)), if can { Sense::click() } else { Sense::hover() });
                let dot = Pos2::new(img.left() + img.width() * fx, img.top() + img.height() * fy);
                let spot = ui.interact(Rect::from_center_size(dot, Vec2::splat(30.0)), Id::unique(("punto", name)), if can { Sense::click() } else { Sense::hover() });
                let sel = can && self.remap_from == Some(id);
                let hot = can && (resp.hovered() || spot.hovered());
                let now = app::target_of(&self.cfg.remaps, id).map(str::to_string);
                // La línea sale recta de la ficha y luego baja al botón.
                let ink = white(if sel { 0.95 } else if hot { 0.7 } else if can { 0.35 } else { 0.14 });
                let from = Pos2::new(if left { chip.right() } else { chip.left() }, chip.center().y);
                let bend = Pos2::new(from.x + if left { 24.0 } else { -24.0 }, from.y);
                p.add(Shape::line(vec![from, bend, dot], Stroke::new(1.5, ink)));
                p.circle_filled(dot, if sel || hot { 7.0 } else { 5.0 }, if now.is_some() { t.ok } else { ink });
                p.circle_stroke(dot, if sel || hot { 7.0 } else { 5.0 }, Stroke::new(1.5, black(0.5)));
                p.rect_filled(chip, 10.0, white(if hot { 0.10 } else if can { 0.06 } else { 0.02 }));
                p.rect_stroke(chip, 10.0, Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { Color32::WHITE } else { white(0.08) }), egui::StrokeKind::Inside);
                w::text_fit(&p, Pos2::new(chip.left() + 14.0, y + 17.0), Align2::LEFT_CENTER, name, bw - 28.0, 13.0, W::Semi, if can { t.t1 } else { t.t3 });
                let sub = if can { Self::action_name(now.as_deref()) } else { "No se puede cambiar".into() };
                w::text_fit(&p, Pos2::new(chip.left() + 14.0, y + 35.0), Align2::LEFT_CENTER, &sub, bw - 28.0, 12.0, W::Regular, if now.is_some() { t.ok } else if can { t.t2 } else { t.t3 });
                if hot {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if can && (resp.clicked() || spot.clicked()) {
                    self.remap_from = Some(id);
                }
            }
        }
        self.remap_note(&p, &t, f.left);
        self.action_panel(ui, f.side, "Elige un botón del ratón y aquí saldrán las opciones.");
        f.card.bottom()
    }

    /// Los ajustes propios del aparato, en columnas.
    fn settings_card(&mut self, ui: &mut egui::Ui, c: Rect, part: Part) -> f32 {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let pad = t.pad;
        let snap = self.snap(part.device_id()).cloned();
        let sets = snap.as_ref().map_or(vec![], |s| s.settings.clone());
        if sets.is_empty() {
            if part != Part::Mouse {
                return c.top() - t.gap;
            }
            let r = Rect::from_min_size(c.min, Vec2::new(c.width(), 96.0));
            w::card(&p, &t, r, 0.0);
            w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_GEAR, "DPI y frecuencia");
            let msg = match self.blocked_by(part) {
                Some(app) => format!("Cierra {app} para cambiarlos desde aquí"),
                None => "Enciende o mueve el ratón para ver sus ajustes".into(),
            };
            w::text(&p, Pos2::new(r.left() + pad, r.top() + pad + 44.0), Align2::LEFT_CENTER, msg, 13.0, W::Regular, t.t2);
            return r.bottom();
        }
        let s = snap.unwrap();
        let keys: Vec<&str> = sets.iter().map(|x| x.key.as_str()).collect();
        let whites = keys.iter().all(|k| k.contains("white"));
        let (slots, h) = app::settings_layout(&keys);
        let r = Rect::from_min_size(c.min, Vec2::new(c.width(), pad * 2.0 + 32.0 + if whites { 22.0 } else { 0.0 } + h));
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_GEAR, if whites { "Corrección de color" } else { "Ajustes" });
        let mut y0 = r.top() + pad + 32.0;
        if whites {
            w::text_fit(&p, Pos2::new(r.left() + pad, y0 + 6.0), Align2::LEFT_CENTER, "Pon las luces en blanco y mueve las barras hasta que se vea igual que el resto.", r.width() - 2.0 * pad, 12.0, W::Regular, t.t2);
            y0 += 22.0;
        }
        let gap = 28.0;
        let full = r.width() - 2.0 * pad + gap;
        for (set, slot) in sets.iter().zip(slots) {
            let sr = Rect::from_min_size(Pos2::new(r.left() + pad + slot.x * full, y0 + slot.y), Vec2::new(slot.w * full - gap, 52.0));
            self.setting(ui, sr, part, &s, set);
        }
        r.bottom()
    }

    /// Velocidad de la bomba y los ventiladores: tres modos fijos y las vueltas de ahora.
    fn cooling_card(&mut self, ui: &mut egui::Ui, c: Rect) -> f32 {
        use hub_devices::lianli::{AUTO, COOLING, CURVE, CUSTOM, FAN_POWER, MODES, POWER, PUMP_MIN_RPM};
        let p = ui.painter().clone();
        let t = self.t.clone();
        let pad = t.pad;
        let Some(s) = self.snap(Part::Aio.device_id()).cloned() else { return c.top() - t.gap };
        let free = self.pin_free || matches!(s.status, DeviceStatus::Ok);
        let now = s.settings.iter().find(|x| x.key == COOLING).and_then(|x| match &x.value {
            SettingValue::Choice(v) => Some(v.clone()),
            _ => None,
        });
        let now = if self.pin_curve { Some(CUSTOM.to_string()) } else if self.pin_temp.is_some() { Some(AUTO.to_string()) } else { now };
        let auto = now.as_deref() == Some(AUTO);
        let custom = now.as_deref() == Some(CUSTOM);
        let temp = self.sensor("cpu", "Temperatura");
        let r = Rect::from_min_size(c.min, Vec2::new(c.width(), pad * 2.0 + 172.0));
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_GEAR, "Velocidad de la bomba y los ventiladores");
        let pump = s.sensors.iter().find(|x| x.label == "Bomba").and_then(|x| x.value);
        let slow = free && pump.is_some_and(|v| v < PUMP_MIN_RPM as f32);
        let (msg, ink) = if slow {
            ("La bomba gira demasiado despacio. Apaga el PC si no sube en unos segundos.", t.warn)
        } else if !free {
            ("Ahora la regula L-Connect. Podrás elegir aquí cuando esté cerrado, también su servicio.", t.t2)
        } else if (auto || custom) && temp.is_none() {
            ("No llega la temperatura del procesador: mientras tanto se queda en Normal, como mínimo.", t.warn)
        } else if auto {
            ("Sube en cuanto el procesador se calienta y baja cuando lleva medio minuto tranquilo.", t.t2)
        } else if custom {
            ("Sigue tu curva según la temperatura del procesador. Muévela aquí debajo.", t.t2)
        } else if now.as_deref().unwrap_or_default().is_empty() {
            ("Sigue con la última velocidad que tuviera guardada. Elige un modo para cambiarla.", t.t2)
        } else {
            ("La velocidad se queda guardada en la propia refrigeración, también con el PC apagado.", t.t2)
        };
        w::text_fit(&p, Pos2::new(r.left() + pad, r.top() + pad + 40.0), Align2::LEFT_CENTER, msg, r.width() - 2.0 * pad, 13.0, W::Regular, ink);
        let gap = 12.0;
        let bw = (r.width() - 2.0 * pad - 4.0 * gap) / 5.0;
        let power = s.sensors.iter().find(|x| x.label == POWER).and_then(|x| x.value).or(self.pin_temp.map(|_| 60.0));
        let fan_power = s.sensors.iter().find(|x| x.label == FAN_POWER).and_then(|x| x.value);
        let level = MODES.iter().find(|m| Some(f32::from(m.1)) == power).map_or("—", |m| m.0);
        let auto_rows = [("Procesador", crate::ui::pages::fmt_sensor(hub_core::SensorKind::TempC, temp)), ("Ahora", if auto && free { level.into() } else { "—".into() })];
        let fixed = MODES.iter().map(|(name, pump, fan)| (*name, [("Bomba", format!("{pump} %")), ("Ventiladores", format!("{fan} %"))]));
        let pct = |v: Option<f32>| if custom && free { v.map_or("—".into(), |v| format!("{v:.0} %")) } else { "Tu curva".to_string() };
        let own_rows = [("Bomba", pct(power)), ("Ventiladores", pct(fan_power))];
        for (i, (name, rows)) in std::iter::once((AUTO, auto_rows)).chain(fixed).chain([(CUSTOM, own_rows)]).enumerate() {
            let br = Rect::from_min_size(Pos2::new(r.left() + pad + i as f32 * (bw + gap), r.top() + pad + 62.0), Vec2::new(bw, 110.0));
            let resp = ui.interact(br, Id::unique(("bomba", i)), if free { egui::Sense::click() } else { egui::Sense::hover() });
            let on = now.as_deref() == Some(name);
            p.rect_filled(br, 12.0, white(if on { 0.12 } else if free && resp.hovered() { 0.08 } else { 0.04 }));
            if on {
                p.rect_stroke(br, 12.0, Stroke::new(1.5, white(0.75)), egui::StrokeKind::Inside);
            }
            let (a, b) = if free { (t.t1, t.t2) } else { (t.t3, t.t3) };
            let x = br.left() + 14.0;
            w::text(&p, Pos2::new(x, br.top() + 24.0), Align2::LEFT_CENTER, name, 16.0, W::Semi, a);
            for (k, (label, v)) in rows.iter().enumerate() {
                let y = br.top() + 56.0 + k as f32 * 26.0;
                w::text(&p, Pos2::new(x, y), Align2::LEFT_CENTER, *label, 13.0, W::Regular, b);
                w::text(&p, Pos2::new(br.right() - 14.0, y), Align2::RIGHT_CENTER, v, 13.0, W::Semi, a);
            }
            if free && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                if name == CUSTOM {
                    self.set_setting(&s.id, CURVE, SettingValue::Choice(self.curve().text()));
                }
                self.set_setting(&s.id, COOLING, SettingValue::Choice(name.to_string()));
            }
        }
        if !custom {
            return r.bottom();
        }
        self.curve_card(ui, Rect::from_min_size(Pos2::new(c.left(), r.bottom() + t.gap), Vec2::new(c.width(), 1.0)), free, temp)
    }

    fn setting(&mut self, ui: &mut egui::Ui, r: Rect, part: Part, s: &crate::worker::Snap, set: &hub_core::Setting) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let y = r.top();
        let busy = !matches!(s.status, DeviceStatus::Ok);
        match (&set.options, &set.value) {
            (SettingOptions::Range { min, max, step }, SettingValue::Int(v)) => {
                w::text_fit(&p, Pos2::new(r.left(), y + 10.0), Align2::LEFT_CENTER, &set.label, r.width() - 72.0, 12.0, W::Regular, t.t2);
                let sr = Rect::from_min_size(Pos2::new(r.left() + 9.0, y + 26.0), Vec2::new(r.width() - 18.0, 14.0));
                let is_dpi = set.key == "dpi";
                let id = Id::unique(("set", part.device_id(), &set.key));
                let (shown, done) = if is_dpi {
                    // Barra logarítmica: el tramo que se usa (400–3200) no queda aplastado en una esquina.
                    let pos = app::dpi_to_pos(*v, *min, *max) * 1000.0;
                    let (sp, dp) = w::slider_commit(ui, sr, pos, 0.0, 1000.0, 1.0, id, !busy);
                    let to = |k: f32| app::pos_to_dpi(k / 1000.0, *min, *max, *step) as f32;
                    (if sp == pos { *v as f32 } else { to(sp) }, dp.map(to))
                } else {
                    w::slider_commit(ui, sr, *v as f32, *min as f32, *max as f32, *step as f32, id, !busy)
                };
                if is_dpi {
                    // DPI rápidos: pulsar aplica; el botón de la derecha guarda o quita el actual.
                    let by = y + 62.0;
                    let mut x = r.left();
                    let presets = self.cfg.dpi_presets.clone();
                    for d in &presets {
                        let label = d.to_string();
                        let kind = if d == v { Btn::Strong } else { Btn::Plain };
                        if w::button(ui, &t, Pos2::new(x, by), false, None, &label, Id::unique(("dpi-rapido", *d)), kind, !busy) && d != v {
                            self.typing = None;
                            self.set_setting(&s.id, &set.key, SettingValue::Int(*d));
                        }
                        x += w::button_width(&p, None, &label) + 6.0;
                    }
                    let saved = presets.contains(v);
                    let label = if saved { "Quitar".to_string() } else { format!("Guardar {v}") };
                    if (saved || presets.len() < 6) && w::button(ui, &t, Pos2::new(r.right(), by), true, None, &label, Id::unique("dpi-guardar"), Btn::Plain, true) {
                        app::toggle_preset(&mut self.cfg.dpi_presets, *v);
                        if let Err(e) = self.cfg.save(&self.dir) {
                            self.say(format!("No se pudieron guardar los DPI rápidos: {e}"));
                        }
                    }
                }
                if let Some(nv) = done {
                    self.typing = None;
                    self.set_setting(&s.id, &set.key, SettingValue::Int(nv as i64));
                }
                // Casilla para escribir el valor a mano (Intro o salir de ella lo aplica).
                let tag = format!("{}:{}", s.id.0, set.key);
                let editing = self.typing.as_ref().is_some_and(|(k, _)| *k == tag);
                let mut buf = if editing { self.typing.as_ref().unwrap().1.clone() } else { (shown as i64).to_string() };
                if busy {
                    w::text(&p, Pos2::new(r.right(), y + 10.0), Align2::RIGHT_CENTER, &buf, 12.0, W::Semi, t.t1);
                    return;
                }
                let resp = ui.put(
                    Rect::from_min_size(Pos2::new(r.right() - 64.0, y - 2.0), Vec2::new(64.0, 22.0)),
                    egui::TextEdit::singleline(&mut buf)
                        .font(crate::theme::font(12.0, W::Semi))
                        .margin(Vec2::new(6.0, 3.0))
                        .align(egui::Align2::RIGHT_CENTER)
                        .char_limit(6)
                        .id(Id::unique(("escribe", part.device_id(), &set.key))),
                );
                if resp.changed() || resp.gained_focus() {
                    self.typing = Some((tag, buf.clone()));
                }
                if resp.lost_focus() && editing {
                    self.typing = None;
                    if let Some(n) = app::typed_dpi(&buf, *min, *max, *step).filter(|n| n != v) {
                        self.set_setting(&s.id, &set.key, SettingValue::Int(n));
                    }
                }
            }
            (SettingOptions::Color, SettingValue::Choice(hex)) => {
                w::text(&p, Pos2::new(r.left(), y + 24.0), Align2::LEFT_CENTER, &set.label, 12.0, W::Regular, t.t2);
                let mut c = Rgb::from_hex(hex).map(|c| [c.r, c.g, c.b]).unwrap_or([255; 3]);
                let field = Rect::from_min_size(Pos2::new(r.right() - 44.0, y + 12.0), Vec2::new(44.0, 24.0));
                if busy {
                    p.rect_filled(field, 6.0, Color32::from_rgb(c[0], c[1], c[2]).gamma_multiply(0.5));
                } else if ui.put(field, |ui: &mut egui::Ui| egui::color_picker::color_edit_button_srgb(ui, &mut c)).changed() {
                    self.set_setting(&s.id, &set.key, SettingValue::Choice(Rgb::new(c[0], c[1], c[2]).to_hex()));
                }
            }
            (SettingOptions::Choices(list), SettingValue::Choice(v)) => {
                w::text(&p, Pos2::new(r.left(), y + 10.0), Align2::LEFT_CENTER, &set.label, 12.0, W::Regular, t.t2);
                let labels: Vec<&str> = list.iter().map(String::as_str).collect();
                let sr = Rect::from_min_size(Pos2::new(r.left(), y + 24.0), Vec2::new(r.width(), 40.0));
                if let Some(i) = w::seg(ui, &t, sr, &labels, list.iter().position(|c| c == v), Id::unique(("set", part.device_id(), &set.key)), 0, &vec![!busy; labels.len()]) {
                    self.set_setting(&s.id, &set.key, SettingValue::Choice(list[i].clone()));
                }
            }
            _ => {}
        }
    }

    /// Corregir una a una las teclas que se ven distintas.
    fn calib_card(&mut self, ui: &mut egui::Ui, c: Rect) -> f32 {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let kb = DeviceId(Part::Kb.device_id().into());
        let saved = self.store.active_profile().and_then(|pr| pr.settings.get(kb.as_str())).cloned();
        let own = app::own_keys(saved.as_ref());
        let unit_h = (c.width() - 2.0 * t.pad - SIDE - 28.0) / keymap::SIZE.0 * keymap::SIZE.1;
        let f = frame(&t, c, 44.0 + unit_h + 16.0 + 30.0 + 44.0);
        f.paint(&p, &t);
        let l = f.left;
        let waiting = self.capture == Some(2);
        w::text(&p, Pos2::new(l.left(), l.top() + 12.0), Align2::LEFT_CENTER, "Toca la tecla que se ve distinta", 15.0, W::Semi, t.t1);
        let label = if waiting { "Pulsa la tecla…" } else { "Elegir pulsándola" };
        if w::button(ui, &t, Pos2::new(l.right(), l.top() + 13.0), true, None, label, Id::unique("calib-elegir"), if waiting { Btn::Strong } else { Btn::Plain }, true) {
            self.capture = if waiting { None } else { Some(2) };
            self.capture_ready = false;
        }
        let map = map_rect(l, l.top() + 44.0);
        let resp = ui.interact(map, Id::unique("mapa-corregir"), Sense::click());
        let unit = map.width() / keymap::SIZE.0;
        let over = resp.hover_pos().map(|q| ((q.x - map.left()) / unit, (q.y - map.top()) / unit));
        let sel = self.calib_key;
        paint_caps(&p, &t, map, over, |led| Cap { ring: sel == Some(led), dot: own.contains(&led), ..Cap::default() });
        if over.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            if let Some(led) = resp.interact_pointer_pos().and_then(|q| cap_at(map, q)) {
                self.calib_key = Some(led);
                self.capture = None;
            }
        }
        // Brillo de todas las teclas que no tienen uno propio.
        let rest = app::key_level(saved.as_ref(), u8::MAX).0;
        let by = map.bottom() + 16.0 + 15.0;
        w::text(&p, Pos2::new(l.left(), by), Align2::LEFT_CENTER, "Brillo del resto", 12.0, W::Regular, t.t2);
        let sr = Rect::from_min_size(Pos2::new(l.left() + 110.0, by - 7.0), Vec2::new(200.0, 14.0));
        let (shown, done) = w::slider_commit(ui, sr, rest as f32, 0.0, 100.0, 1.0, Id::unique("calib-resto"), true);
        w::text(&p, Pos2::new(sr.right() + 18.0, by), Align2::LEFT_CENTER, format!("{shown:.0} %"), 12.0, W::Semi, t.t1);
        if let Some(n) = done {
            // «El resto» no incluye la tecla elegida: se queda con el brillo que tenía.
            if let Some((k, (level, false))) = sel.map(|k| (k, app::key_level(saved.as_ref(), k))) {
                self.set_setting(&kb, &format!("level_{k}"), SettingValue::Int(level as i64));
            }
            self.set_setting(&kb, "level_rest", SettingValue::Int(n as i64));
        }
        if (!own.is_empty() || rest < 100) && w::button(ui, &t, Pos2::new(l.right(), by), true, Some(w::I_DELETE), "Quitar todos los ajustes", Id::unique("calib-quitar-todos"), Btn::Plain, true) {
            for k in &own {
                self.set_setting(&kb, &format!("key_{k}"), SettingValue::Choice(String::new()));
                self.set_setting(&kb, &format!("level_{k}"), SettingValue::Choice(String::new()));
            }
            self.set_setting(&kb, "level_rest", SettingValue::Int(100));
        }
        w::text_fit(&p, Pos2::new(l.left(), l.bottom() - 8.0), Align2::LEFT_CENTER, "Las del punto verde ya están ajustadas. Solo se nota en color fijo y tarda unos segundos.", l.width(), 12.0, W::Regular, t.t3);

        // Las barras de la tecla elegida.
        let s = f.side;
        let Some(k) = sel else {
            w::text(&p, Pos2::new(s.left(), s.top() + 12.0), Align2::LEFT_CENTER, "Color y brillo", 15.0, W::Semi, t.t1);
            w::text_wrap(&p, Pos2::new(s.left(), s.top() + 32.0), "Elige una tecla en el dibujo y aquí saldrán sus barras.", s.width(), 12.0, t.t2);
            return f.card.bottom();
        };
        let name = LED_KEYS.iter().find(|x| x.1 == k).map_or("", |x| x.2);
        w::text_fit(&p, Pos2::new(s.left(), s.top() + 12.0), Align2::LEFT_CENTER, &format!("Tecla {name}"), s.width(), 15.0, W::Semi, t.t1);
        let (white_k, is_own) = app::key_white(saved.as_ref(), k);
        let (level, own_level) = app::key_level(saved.as_ref(), k);
        let bars = [("Rojo", white_k.r, 255.0), ("Verde", white_k.g, 255.0), ("Azul", white_k.b, 255.0), ("Brillo", level, 100.0)];
        for (i, (label, v, max)) in bars.into_iter().enumerate() {
            let yy = s.top() + 44.0 + i as f32 * 48.0;
            let sr = Rect::from_min_size(Pos2::new(s.left() + 9.0, yy + 22.0), Vec2::new(s.width() - 18.0, 14.0));
            let (shown, done) = w::slider_commit(ui, sr, v as f32, 0.0, max, 1.0, Id::unique(("calib", k, i)), true);
            w::text(&p, Pos2::new(s.left(), yy + 8.0), Align2::LEFT_CENTER, label, 12.0, W::Regular, t.t2);
            let unit = if i == 3 { " %" } else { "" };
            w::text(&p, Pos2::new(s.right(), yy + 8.0), Align2::RIGHT_CENTER, format!("{shown:.0}{unit}"), 12.0, W::Semi, t.t1);
            let Some(n) = done.map(|n| n as u8) else { continue };
            let next = match i {
                0 => Rgb { r: n, ..white_k },
                1 => Rgb { g: n, ..white_k },
                2 => Rgb { b: n, ..white_k },
                _ => {
                    self.set_setting(&kb, &format!("level_{k}"), SettingValue::Int(n as i64));
                    continue;
                }
            };
            self.set_setting(&kb, &format!("key_{k}"), SettingValue::Choice(next.to_hex()));
        }
        if (is_own || own_level) && w::button(ui, &t, Pos2::new(s.left(), s.top() + 44.0 + 4.0 * 48.0 + 19.0), false, Some(w::I_DELETE), "Quitar el ajuste de esta tecla", Id::unique("calib-quitar"), Btn::Plain, true) {
            self.set_setting(&kb, &format!("key_{k}"), SettingValue::Choice(String::new()));
            self.set_setting(&kb, &format!("level_{k}"), SettingValue::Choice(String::new()));
        }
        f.card.bottom()
    }

    /// Pestaña «Color de las teclas».
    fn paint_card(&mut self, ui: &mut egui::Ui, c: Rect) -> f32 {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let kb = DeviceId(Part::Kb.device_id().into());
        let saved = self.store.active_profile().and_then(|pr| pr.settings.get(kb.as_str())).cloned();
        let painted = keymap::painted(saved.as_ref());
        let light = self.light_of(Some(Part::Kb));
        let fixed = light.effect == Effect::Static && light.brightness > 0;
        let mut c = c;
        if !fixed {
            let r = Rect::from_min_size(c.min, Vec2::new(c.width(), 54.0));
            w::card(&p, &t, r, 0.0);
            let now = crate::ui::effects::name(light.effect);
            w::text(&p, Pos2::new(r.left() + t.pad, r.center().y), Align2::LEFT_CENTER, format!("El teclado está en «{now}». Los colores por tecla solo se ven en «Fijo»."), 13.0, W::Regular, t.warn);
            if w::button(ui, &t, Pos2::new(r.right() - 12.0, r.center().y), true, None, "Poner solo el teclado en fijo", Id::unique("pinta-fijo"), Btn::Strong, true) {
                self.fix_keyboard();
            }
            c = c.translate(Vec2::new(0.0, 54.0 + t.gap));
        }
        let unit_h = (c.width() - 2.0 * t.pad - SIDE - 28.0) / keymap::SIZE.0 * keymap::SIZE.1;
        let f = frame(&t, c, 44.0 + unit_h + 16.0 + 30.0 + 28.0);
        f.paint(&p, &t);
        let l = f.left;
        // Grupos.
        let all: BTreeSet<u8> = keymap::caps().iter().map(|k| k.led).collect();
        let mut x = l.left();
        for (label, leds) in std::iter::once(("Todas", all.iter().copied().collect::<Vec<u8>>())).chain(keymap::GROUPS.iter().map(|g| (g.0, g.1.to_vec()))) {
            let on = leds.iter().all(|l| self.paint_sel.contains(l));
            if w::button(ui, &t, Pos2::new(x, l.top() + 13.0), false, None, label, Id::unique(("pinta-grupo", label)), if on { Btn::Strong } else { Btn::Plain }, true) {
                for l in leds {
                    if on {
                        self.paint_sel.remove(&l);
                    } else {
                        self.paint_sel.insert(l);
                    }
                }
            }
            x += w::button_width(&p, None, label) + 6.0;
        }
        // Mapa.
        let map = map_rect(l, l.top() + 44.0);
        let unit = map.width() / keymap::SIZE.0;
        let at = |pos: Pos2| ((pos.x - map.left()) / unit, (pos.y - map.top()) / unit);
        let resp = ui.interact(map, Id::unique("pinta-mapa"), Sense::click_and_drag());
        if resp.drag_started() {
            self.paint_drag = ui.input(|i| i.pointer.press_origin()).map(at);
        }
        let end = ui.input(|i| i.pointer.latest_pos()).map(at);
        let mut boxed = BTreeSet::new();
        if let (Some(a), Some(b)) = (self.paint_drag, end) {
            boxed = keymap::inside(a, b);
            if resp.drag_stopped() {
                self.paint_sel.append(&mut boxed.clone());
            }
        }
        if !resp.dragged() {
            self.paint_drag = None;
        }
        if resp.clicked() {
            if let Some(led) = resp.interact_pointer_pos().and_then(|q| cap_at(map, q)) {
                if !self.paint_sel.remove(&led) {
                    self.paint_sel.insert(led);
                }
            }
        }
        let over = resp.hover_pos().map(at);
        if over.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        paint_caps(&p, &t, map, over, |led| Cap {
            fill: painted.get(&led).map(|c| rgb32(*c)),
            faint: Some(rgb32(light.color)),
            ring: self.paint_sel.contains(&led) || boxed.contains(&led),
            ..Cap::default()
        });
        if let (Some(a), Some(b)) = (self.paint_drag, end) {
            let q = |v: (f32, f32)| map.min + Vec2::new(v.0, v.1) * unit;
            let bx = Rect::from_two_pos(q(a), q(b)).intersect(map);
            p.rect_filled(bx, 4.0, white(0.08));
            p.rect_stroke(bx, 4.0, Stroke::new(1.0, white(0.6)), egui::StrokeKind::Inside);
        }
        // Debajo: qué se puede hacer con lo elegido.
        let by = map.bottom() + 16.0 + 15.0;
        let n = self.paint_sel.len();
        let mut bx = l.left();
        let has_paint = self.paint_sel.iter().any(|l| painted.contains_key(l));
        if w::button(ui, &t, Pos2::new(bx, by), false, None, "Soltar selección", Id::unique("pinta-soltar"), Btn::Plain, n > 0) {
            self.paint_sel.clear();
        }
        bx += w::button_width(&p, None, "Soltar selección") + 6.0;
        if w::button(ui, &t, Pos2::new(bx, by), false, None, "Quitar color a las elegidas", Id::unique("pinta-quitar"), Btn::Plain, has_paint) {
            let sel = self.paint_sel.clone();
            self.paint_keys(&sel, None);
        }
        if w::button(ui, &t, Pos2::new(l.right(), by), true, Some(w::I_DELETE), "Quitar todos los colores", Id::unique("pinta-quitar-todos"), Btn::Plain, !painted.is_empty()) {
            self.paint_keys(&all, None);
        }
        w::text_fit(&p, Pos2::new(l.left(), l.bottom() - 6.0), Align2::LEFT_CENTER, "Toca teclas sueltas o arrastra para coger varias. El teclado tarda unos segundos en cambiar.", l.width(), 12.0, W::Regular, t.t3);

        // A la derecha: el color.
        let s = f.side;
        let head = match n {
            0 => "Elige teclas en el dibujo".to_string(),
            1 => {
                let led = self.paint_sel.first().copied().unwrap_or(0);
                format!("Tecla {}", LED_KEYS.iter().find(|k| k.1 == led).map_or("", |k| k.2))
            }
            _ => format!("{n} teclas elegidas"),
        };
        w::text_fit(&p, Pos2::new(s.left(), s.top() + 12.0), Align2::LEFT_CENTER, &head, s.width(), 15.0, W::Semi, t.t1);
        let sv = Rect::from_min_size(Pos2::new(s.left(), s.top() + 44.0), Vec2::new(s.width(), (s.height() - 44.0 - 122.0).max(96.0)));
        let hue = Rect::from_min_size(Pos2::new(s.left(), sv.bottom() + 14.0), Vec2::new(s.width(), 12.0));
        let (changed, mut apply) = colour_picker(ui, sv, hue, &mut self.paint_hsv, "pinta");
        let colour = |hsv: [f32; 3]| hsv_to_rgb(hsv[0], hsv[1], hsv[2]);
        if changed {
            self.paint_hex = colour(self.paint_hsv).to_hex();
        }
        let sy = hue.bottom() + 14.0;
        let sample = Rect::from_min_size(Pos2::new(s.left(), sy), Vec2::splat(30.0));
        p.rect_filled(sample, 9.0, rgb32(colour(self.paint_hsv)));
        p.rect_stroke(sample, 9.0, Stroke::new(1.0, white(0.2)), egui::StrokeKind::Inside);
        let bw = w::button_width(&p, None, "Pintar");
        let field = Rect::from_min_max(Pos2::new(sample.right() + 8.0, sy), Pos2::new(s.right() - bw - 8.0, sy + 30.0));
        p.rect_filled(field, 9.0, black(0.25));
        p.rect_stroke(field, 9.0, Stroke::new(1.0, white(0.08)), egui::StrokeKind::Inside);
        let te = ui.put(
            field.shrink2(Vec2::new(10.0, 0.0)),
            egui::TextEdit::singleline(&mut self.paint_hex).font(crate::theme::font(13.0, W::Regular)).frame(egui::Frame::NONE).align(egui::Align2::LEFT_CENTER).char_limit(7),
        );
        let mut picked = None;
        if te.lost_focus() {
            // Al salir de la casilla sin cambiar nada no se pinta.
            picked = Rgb::from_hex(&format!("#{}", self.paint_hex.trim().trim_start_matches('#'))).ok().filter(|c| *c != colour(self.paint_hsv));
            if picked.is_none() {
                self.paint_hex = colour(self.paint_hsv).to_hex();
            }
        }
        apply |= w::button(ui, &t, Pos2::new(s.right(), sy + 15.0), true, None, "Pintar", Id::unique("pinta-ya"), Btn::Strong, n > 0);
        let colors: Vec<Color32> = PRESETS.iter().map(|c| rgb32(*c)).collect();
        if let Some(i) = w::swatches(ui, Pos2::new(s.left(), sy + 30.0 + 23.0), 18.0, (s.width() - 18.0 * 8.0) / 7.0, &colors, Id::unique("pinta-ps")) {
            picked = Some(PRESETS[i]);
        }
        if let Some(c) = picked {
            let (h, s, v) = crate::theme::rgb_to_hsv(c);
            self.paint_hsv = [if s > 0.0 { h } else { self.paint_hsv[0] }, s, v];
            self.paint_hex = c.to_hex();
            apply = true;
        }
        if apply && n > 0 {
            let sel = self.paint_sel.clone();
            self.paint_keys(&sel, Some(picked.unwrap_or_else(|| colour(self.paint_hsv))));
        }
        f.card.bottom()
    }
}
