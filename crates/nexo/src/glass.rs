//! Paneles lisos, como la app de música.

use crate::theme::{white, Theme};
use eframe::egui::{self, Color32, Painter, Rect};

/// Panel liso, como la app de música: relleno casi transparente y un filo de 1 px.
/// `lift` (0..1) lo aclara un poco al pasar el ratón o al seleccionarlo.
pub fn glass(p: &Painter, t: &Theme, rect: Rect, radius: f32, lift: f32, opacity: f32) {
    if opacity <= 0.001 {
        return;
    }
    let a = |c: Color32, extra: f32| white((c.a() as f32 / 255.0 + extra * lift) * opacity);
    p.rect(rect, radius, a(t.panel, 0.035), egui::Stroke::new(1.0, a(t.edge, 0.05)), egui::StrokeKind::Inside);
}
