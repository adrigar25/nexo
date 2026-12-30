//! «Novedades»: qué trae cada versión de Nexo. Sale de `CHANGELOG.md`, que va dentro del programa.
//! Se lee cuando se quiera desde Ajustes, y sale sola una vez después de actualizar.

use crate::theme::{black, font, white, Theme, W};
use crate::ui::{Modal, Nexo};
use crate::update::State;
use crate::widgets as w;
use eframe::egui::{self, Align2, Color32, Id, Painter, Pos2, Rect, Sense, Vec2};
use hub_system::selfupdate::{is_newer, VERSION};
use std::path::Path;

/// La última versión cuyas novedades ha visto el usuario.
const SEEN: &str = "novedades-vistas.txt";

const TEXT: &str = include_str!("../../../CHANGELOG.md");

#[derive(Debug, Default, Clone, PartialEq)]
struct Entry {
    version: String,
    date: String,
    summary: String,
    changes: Vec<String>,
}

/// `## 0.2.4 — 30/12/2026`, una frase y su lista.
fn parse(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    for l in text.lines().map(str::trim) {
        if let Some(h) = l.strip_prefix("## ") {
            let (v, d) = h.split_once(" — ").unwrap_or((h, ""));
            out.push(Entry { version: v.into(), date: d.into(), ..Default::default() });
        } else if let Some(e) = out.last_mut() {
            match l.strip_prefix("- ") {
                Some(c) => e.changes.push(c.into()),
                None if e.summary.is_empty() => e.summary = l.into(),
                None => {}
            }
        }
    }
    out
}

/// Desde qué versión hay que contar lo nuevo al abrir, si hay algo que contar. `known`: ya usaba Nexo antes.
fn since(list: &[Entry], seen: Option<&str>, known: bool, now: &str) -> Option<String> {
    match seen {
        Some(v) if is_newer(v, now) => Some(v.into()),
        Some(_) => None,
        // Viene de una versión que aún no lo apuntaba: se cuenta la de ahora.
        None if known => list.iter().map(|e| &e.version).find(|v| is_newer(v, now)).cloned(),
        None => None,
    }
}

/// Al abrir Nexo. Recién instalado no hay nada que contar.
pub fn pending(dir: &Path, known: bool) -> Option<Modal> {
    let seen = std::fs::read_to_string(dir.join(SEEN)).ok();
    let from = since(&parse(TEXT), seen.as_deref().map(str::trim), known, VERSION);
    if from.is_none() {
        mark_seen(dir);
    }
    from.map(|v| Modal::Changelog(Some(v)))
}

fn mark_seen(dir: &Path) {
    let file = dir.join(SEEN);
    if std::fs::read_to_string(&file).ok().as_deref() != Some(VERSION) {
        let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(file, VERSION));
    }
}

/// Dibuja las versiones a partir de `y` y devuelve dónde acaban.
fn entries(q: &Painter, t: &Theme, list: &[Entry], x: std::ops::RangeInclusive<f32>, mut y: f32) -> f32 {
    let (x0, x1) = (*x.start(), *x.end());
    for (i, e) in list.iter().enumerate() {
        if i > 0 {
            w::hline(q, t, x0..=x1, y + 8.0);
            y += 24.0;
        }
        let v = w::text(q, Pos2::new(x0, y + 10.0), Align2::LEFT_CENTER, format!("Nexo {}", e.version), 15.0, W::Semi, t.t1);
        let tag = match () {
            _ if VERSION == e.version => Some(("La que tienes", w::Tone::Plain)),
            _ if is_newer(VERSION, &e.version) => Some(("Nueva", w::Tone::Warn)),
            _ => None,
        };
        if let Some((s, tone)) = tag {
            w::tag(q, t, Pos2::new(v.right() + 10.0, y + 10.0), false, s, None, tone);
        }
        w::text(q, Pos2::new(x1, y + 10.0), Align2::RIGHT_CENTER, &e.date, 12.0, W::Regular, t.t3);
        y += 28.0;
        let mut para = |x: f32, s: &str, size: f32, c: Color32, dot: bool| {
            let g = q.layout(s.to_string(), font(size, W::Regular), c, x1 - 8.0 - x);
            let h = g.size().y;
            if dot {
                q.circle_filled(Pos2::new(x - 9.0, y + 8.5), 1.8, t.t3);
            }
            q.galley(Pos2::new(x, y), g, c);
            y += h + 6.0;
        };
        if !e.summary.is_empty() {
            para(x0, &e.summary, 13.0, t.t1, false);
        }
        for c in &e.changes {
            para(x0 + 14.0, c, 12.5, t.t2, true);
        }
    }
    y
}

impl Nexo {
    /// Lo de cada versión, la más nueva arriba. Con `since`, solo lo que ha llegado después de esa.
    pub fn changelog(&mut self, ui: &mut egui::Ui, r: Rect, since: Option<String>) {
        let (p, t) = (ui.painter().clone(), self.t.clone());
        let mut list = parse(TEXT);
        match (&since, &*self.updater.state.lock().unwrap()) {
            (Some(v), _) => list.retain(|e| is_newer(v, &e.version)),
            // La que aún no está puesta trae su lista con ella.
            (None, State::Available(m) | State::Ready(m)) => list.insert(0, Entry { version: m.version.clone(), changes: m.notes.clone(), ..Default::default() }),
            _ => {}
        }
        let (title, sub, close) = match since {
            Some(_) => ("Nexo se ha actualizado", "Esto es lo nuevo", "Entendido"),
            None => ("Novedades", "Qué trae cada versión de Nexo", "Listo"),
        };
        let (pad, head, foot) = (26.0, 84.0, 20.0);
        let width = (r.width() - 80.0).min(620.0);
        // Tan alta como lo que cuenta, hasta donde quepa.
        let height = entries(&p.with_clip_rect(Rect::NOTHING), &t, &list, 0.0..=width - 2.0 * pad, 0.0);
        let card = Rect::from_center_size(r.center(), Vec2::new(width, (head + height + foot).min(r.height() - 80.0).min(600.0)));

        let back = ui.interact(r, Id::unique("nov-fondo"), Sense::click());
        p.rect_filled(r, 0.0, black(0.5));
        ui.interact(card, Id::unique("nov-panel"), Sense::click());
        p.rect_filled(card, 22.0, Color32::from_rgb(0x15, 0x15, 0x1A));
        w::text(&p, Pos2::new(card.left() + pad, card.top() + 34.0), Align2::LEFT_CENTER, title, 20.0, W::Display, t.t1);
        w::text(&p, Pos2::new(card.left() + pad, card.top() + 58.0), Align2::LEFT_CENTER, sub, 12.0, W::Regular, t.t2);
        let done = w::button(ui, &t, Pos2::new(card.right() - pad, card.top() + 42.0), true, None, close, Id::unique("nov-listo"), w::Btn::Strong, true);

        let view = Rect::from_min_max(Pos2::new(card.left() + pad, card.top() + head), Pos2::new(card.right() - pad, card.bottom() - foot));
        let id = Id::unique("nov-scroll");
        let mut off = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default();
        if ui.rect_contains_pointer(card) {
            off -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        let max = (height - view.height()).max(0.0);
        off = off.clamp(0.0, max);
        entries(&p.with_clip_rect(view), &t, &list, view.left()..=view.right(), view.top() - off);
        ui.data_mut(|d| d.insert_temp(id, off));
        if max > 0.5 {
            let h = (view.height() * view.height() / height).max(30.0);
            p.rect_filled(Rect::from_min_size(Pos2::new(card.right() - 12.0, view.top() + (view.height() - h) * off / max), Vec2::new(3.0, h)), 2.0, white(0.18));
        }
        if done || back.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.modal = None;
            ui.data_mut(|d| d.remove::<f32>(id));
            if !self.dry_run {
                mark_seen(&self.dir);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_news_come_once_and_never_on_a_new_install() {
        let list: Vec<Entry> = ["1.2.0", "1.1.0", "1.0.0"].into_iter().map(|v| Entry { version: v.into(), ..Default::default() }).collect();
        let s = |seen, known| since(&list, seen, known, "1.2.0");
        assert_eq!(s(Some("1.0.0"), true).as_deref(), Some("1.0.0"), "también lo de la que se saltó");
        assert_eq!(s(Some("1.2.0"), true), None, "ya vista");
        assert_eq!(s(None, true).as_deref(), Some("1.1.0"), "viene de una que no lo apuntaba");
        assert_eq!(s(None, false), None, "recién instalado");
        assert_eq!(s(Some("roto"), true), None);

        let dir = tempfile::tempdir().unwrap();
        assert!(pending(dir.path(), false).is_none());
        assert!(pending(dir.path(), true).is_none(), "y queda apuntada");
        std::fs::write(dir.path().join(SEEN), "0.2.0").unwrap();
        assert!(matches!(pending(dir.path(), true), Some(Modal::Changelog(Some(v))) if v == "0.2.0"));
        assert!(pending(dir.path(), true).is_some(), "sigue pendiente hasta cerrarla");
        mark_seen(dir.path());
        assert!(pending(dir.path(), true).is_none());
    }

    /// Sin esto, las pruebas de GitHub no pasan y la versión no se publica.
    #[test]
    fn every_version_says_when_and_what() {
        let list = parse(TEXT);
        assert_eq!(list[0].version, VERSION, "la versión nueva tiene que estar en CHANGELOG.md");
        for e in &list {
            let d: Vec<u32> = e.date.split('/').filter_map(|n| n.parse().ok()).collect();
            assert!(matches!(d[..], [1..=31, 1..=12, 2026..=2099]), "{}: fecha «{}»", e.version, e.date);
            assert!(!e.summary.is_empty() && !e.changes.is_empty(), "{}: falta el resumen o la lista", e.version);
        }
        assert!(list.windows(2).all(|w| is_newer(&w[1].version, &w[0].version)), "la más nueva, arriba");
    }
}
