//! Las páginas de la ventana, siguiendo el prototipo aprobado (`docs/prototipo/index.html`).

use super::{Modal, Nexo, Page};
use crate::worker::Cmd;
use hub_core::anim;
use crate::app;
use crate::pc3d::Led;
use crate::tower::{self, Piece, OUTPUTS};
use crate::art::{self, Item, Lit, Part, Photo, Scene};
use crate::theme::{black, hsv_to_rgb, rgb32, white, Theme, W};
use crate::widgets::{self as w, Btn, Tone};
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use hub_core::config::{self, OPT_IN};
use hub_core::{DeviceId, DeviceStatus, Effect, Lighting, Rgb, SensorKind, SettingOptions, SettingValue};
use hub_system::startup;
use hub_system::system::{self, Target};
use hub_system::updates::{Check, Component};

#[path = "device.rs"]
mod device;
#[path = "curve.rs"]
mod curve;

const PRESETS: [Rgb; 8] = [
    Rgb::new(0xFF, 0x6A, 0x1A),
    Rgb::new(0xFF, 0x2D, 0x55),
    Rgb::new(0xFF, 0x00, 0x33),
    Rgb::new(0xA1, 0x00, 0xFF),
    Rgb::new(0x5A, 0x81, 0xFF),
    Rgb::new(0x00, 0xC2, 0xFF),
    Rgb::new(0x21, 0xD4, 0xA6),
    Rgb::new(0xFF, 0xFF, 0xFF),
];
/// Datos que enseña cada tarjeta de la lista: los mismos en todas, para que midan igual.
const CARD_ROWS: usize = 3;
/// Alto del botón que abre la galería de efectos.
const FX_H: f32 = 60.0;
/// Alto del recuadro «Seguir al teclado», con su margen.
const BEAT_H: f32 = 82.0;
/// Lo fijo de cada pieza: nombre completo, corto, icono y app oficial.
struct Info {
    full: &'static str,
    short: &'static str,
    icon: &'static str,
    app: Option<(&'static str, Target)>,
    /// Fila de Actualizaciones que le corresponde.
    update: Option<&'static str>,
}

/// Aire entre los aparatos y el escritorio en Inicio.
const HOME_AIR: f32 = 34.0;

fn info(p: Part) -> Info {
    let i = |full, short, icon, app, update| Info { full, short, icon, app, update };
    match p {
        Part::Gpu => i("Gigabyte RTX 4070 GAMING OC", "Gráfica", w::I_MONITOR, Some(("Control Center", system::GIGABYTE)), Some("Gráfica")),
        Part::Board => i("MSI MPG B550 Gaming Plus", "Placa", w::I_CHIP, Some(("MSI Center", system::MSI)), Some("BIOS de la placa")),
        Part::Aio => i("Lian Li Galahad II Trinity", "Refrigeración", w::I_THERMO, Some(("L-Connect 3", system::L_CONNECT)), Some("Refrigeración líquida")),
        Part::Kb => i("Ozone Battle Royale", "Teclado", w::I_KEYBOARD, Some(("Ozone", system::OZONE)), Some("Teclado")),
        Part::Ds4 => i("DualShock 4", "Mando", w::I_PAD, None, None),
        Part::Mouse => i("Logitech PRO X SUPERLIGHT 2", "Ratón", w::I_MOUSE, Some(("G HUB", system::G_HUB)), Some("Ratón y receptor")),
        Part::Head => i("Logitech PRO X 2 LIGHTSPEED", "Cascos", w::I_HEAD, Some(("G HUB", system::G_HUB)), Some("Cascos")),
        Part::Ram => i("G.Skill Trident Z RGB", "Memoria", w::I_CHIP, Some(("MSI Center", system::MSI)), None),
        Part::Strip => i("Tira LED Govee H6159", "Escritorio", w::I_BULB, None, None),
    }
}

/// Un ventilador a línea: marco redondo y cuatro aspas.
fn fan_icon(p: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.4, col);
    p.circle_stroke(c, 8.5, s);
    p.circle_filled(c, 1.7, col);
    for k in 0..4 {
        let blade = (0..=10)
            .map(|i| {
                let f = i as f32 / 10.0;
                let a = k as f32 * std::f32::consts::FRAC_PI_2 + 1.1 * f;
                c + Vec2::angled(a) * (1.7 + 4.8 * f)
            })
            .collect();
        p.add(egui::Shape::line(blade, s));
    }
}

/// Fila de «Actualizaciones» que corresponde a un aparato.
pub fn update_for(part: Part, comps: &[Component]) -> Option<&Component> {
    let name = info(part).update?;
    comps.iter().find(|c| c.name == name)
}

/// El botón de la app sobra si «Actualizar» ya abre ese mismo programa.
pub fn show_app_button(app: system::Target, update: Option<system::Target>) -> bool {
    update != Some(app)
}

/// App del gestor de arranque que bloquea un aparato, si se puede quitar sin riesgo.
/// L-Connect no: regula la bomba y los ventiladores.
pub fn startup_id_for(official: &str) -> Option<&'static str> {
    let id = match official {
        "MSI Center" => "msi",
        "Gigabyte Control Center" => "gigabyte",
        "Logitech G HUB" => "ghub",
        "Ozone" => "ozone",
        _ => return None,
    };
    startup::app(id).filter(|a| !a.keep).map(|a| a.id)
}

/// ¿Se puede cerrar al momento la app que bloquea un aparato? L-Connect no: lleva la bomba.
pub fn closable(official: &str) -> bool {
    matches!(official, "MSI Center" | "Gigabyte Control Center" | "Logitech G HUB" | "Ozone")
}

/// Nombre corto de la app para un botón («Gigabyte Control Center» → «Control Center»).
pub fn short_app(official: &str) -> &str {
    official.strip_prefix("Gigabyte ").or_else(|| official.strip_prefix("Logitech ")).unwrap_or(official)
}

/// Número con coma decimal.
pub fn es_num(v: f32, decimals: usize) -> String {
    format!("{v:.decimals$}").replace('.', ",")
}

pub fn fmt_sensor(kind: SensorKind, v: Option<f32>) -> String {
    let Some(v) = v else { return "—".into() };
    match kind {
        SensorKind::TempC => format!("{v:.0} °C"),
        SensorKind::Percent => format!("{v:.0}%"),
        SensorKind::Mhz if v >= 1000.0 => format!("{} GHz", es_num(v / 1000.0, 1)),
        SensorKind::Mhz => format!("{v:.0} MHz"),
        SensorKind::Rpm => format!("{v:.0} rpm"),
        SensorKind::Watts => format!("{v:.0} W"),
        SensorKind::MiB => format!("{} GB", es_num(v / 1024.0, 1)),
        SensorKind::GiB => format!("{v:.0} GB"),
        SensorKind::Flag => if v > 0.0 { "Sí" } else { "No" }.into(),
    }
}

/// Descripción corta de una luz («Fijo · 80%»).
pub fn light_text(l: Option<Lighting>) -> String {
    match l {
        None => "Sin luces guardadas".into(),
        Some(l) if l.effect == Effect::Off || l.brightness == 0 => "Todas las luces apagadas".into(),
        Some(l) => format!("{} · {}%", super::effects::name(l.effect), l.brightness),
    }
}

/// Celda de la rejilla de 4 columnas.
fn cell(t: &Theme, c: Rect, col: usize, span: usize, y: f32, h: f32) -> Rect {
    let cw = (c.width() - 3.0 * t.gap) / 4.0;
    let x = c.left() + col as f32 * (cw + t.gap);
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(cw * span as f32 + t.gap * (span - 1) as f32, h))
}

/// Número grande con su unidad pequeña al lado.
fn big(p: &egui::Painter, t: &Theme, pos: Pos2, value: &str, unit: &str) {
    let r = w::text(p, pos, Align2::LEFT_TOP, value, 34.0, W::Display, t.t1);
    w::text(p, Pos2::new(r.right() + 3.0, r.top() + 8.0), Align2::LEFT_TOP, unit, 14.0, W::Regular, t.t2);
}

/// Datos pequeños al pie de una tarjeta: etiqueta arriba y valor debajo.
fn meta(p: &egui::Painter, t: &Theme, left: Pos2, items: &[(&str, String)], width: f32) {
    let step = width / items.len().max(1) as f32;
    for (i, (k, v)) in items.iter().enumerate() {
        let x = left.x + i as f32 * step;
        w::text(p, Pos2::new(x, left.y), Align2::LEFT_TOP, k, 11.0, W::Regular, t.t3);
        w::text_fit(p, Pos2::new(x, left.y + 16.0), Align2::LEFT_TOP, v, step - 6.0, 13.0, W::Semi, t.t1);
    }
}

impl Nexo {
    pub(super) fn sensor(&self, id: &str, label: &str) -> Option<f32> {
        if let (Some(v), "cpu", "Temperatura") = (self.pin_temp, id, label) {
            return Some(v);
        }
        self.snap(id)?.sensors.iter().find(|s| s.label == label)?.value
    }

    /// Estado de una pieza en palabras, para tarjetas y tiras.
    fn part_status(&self, p: Part) -> (String, Tone) {
        self.light_status(p, &self.light_id(p))
    }

    /// Estado de un aparato con la luz de una de sus salidas.
    fn light_status(&self, p: Part, light: &DeviceId) -> (String, Tone) {
        let id = p.device_id();
        let Some(s) = self.snap(id) else {
            return (if self.detecting { "Buscando…".into() } else { "No detectado".into() }, Tone::Plain);
        };
        if s.effects.is_empty() {
            return ("Sin luces".into(), Tone::Plain);
        }
        if !config::allowed(&self.cfg.enabled, id) {
            return ("Desactivado".into(), Tone::Plain);
        }
        match s.status {
            DeviceStatus::Blocked(_) => ("Bloqueada".into(), Tone::Warn),
            DeviceStatus::Disconnected => ("Desconectado".into(), Tone::Plain),
            DeviceStatus::Ok => (light_text(self.store.lighting_for(light)), Tone::Plain),
        }
    }

    fn blocked_by(&self, p: Part) -> Option<&'static str> {
        match self.snap(p.device_id())?.status {
            DeviceStatus::Blocked(a) => Some(a),
            _ => None,
        }
    }

    /// Escena interactiva. Devuelve la pieza pulsada. Con `split`, cada pieza que se ilumina aparte tiene su casilla.
    fn scene(&mut self, ui: &egui::Ui, r: Rect, air: f32, now: f64, id: &str, split: bool) -> Option<Item> {
        let p = ui.painter().clone();
        let scene = if split { Scene::split(r, air, &tower::slots(&self.cfg)) } else { Scene::new(r, air) };
        let resp = ui.interact(r, Id::unique(id), Sense::click());
        let hover = resp.hover_pos().and_then(|pos| scene.hit(pos));
        if hover.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let chosen = self.sel_id();
        // Luz, contorno e imagen de cada casilla.
        let looks: Vec<(Item, Lit, f32, Option<Photo>)> = scene
            .items()
            .into_iter()
            .map(|i| {
                let lit = match i.zone {
                    Some(z) => self.lit_key(i.part, z, z, now),
                    None => self.lit_for(i.part, now),
                };
                let on = chosen.as_ref().is_some_and(|c| i.zone.map_or_else(|| self.light_id(i.part), |z| DeviceId(z.into())) == *c);
                let o = if on { 0.6 } else if hover.as_ref() == Some(&i) { 0.36 } else { 0.16 };
                let photo = match self.portrait(ui.ctx(), i.pic) {
                    Some(t) => Some(Photo::Lit([t[0].id(), t[1].id()], t[0].resolution_vec2())),
                    None => self.photo_big(ui.ctx(), i.part).map(|t| Photo::Flat(t.id(), t.resolution_vec2())),
                };
                (i, lit, o, photo)
            })
            .collect();
        let of = |i: &Item| looks.iter().find(|l| l.0 == *i);
        scene.paint(&p, |i| of(i).map_or((Lit::OFF, 0.16), |l| (l.1, l.2)), self.t.t3, |part| info(part).short, |i| of(i).and_then(|l| l.3), self.board_hole);
        if resp.clicked() {
            return resp.interact_pointer_pos().and_then(|pos| scene.hit(pos));
        }
        None
    }

    /// La torre en 3D: se gira arrastrando, se acerca con la rueda y al pulsar una pieza se elige.
    fn tower_scene(&mut self, ui: &egui::Ui, r: Rect, now: f64) {
        let (p, t) = (ui.painter().clone(), self.t.clone());
        let resp = ui.interact(r, Id::unique("torre"), Sense::click_and_drag());
        if let Some(e) = self.tower.error() {
            w::text(&p, r.center(), Align2::CENTER_CENTER, format!("No se puede dibujar en 3D: {e}"), 13.0, W::Regular, t.warn);
            return;
        }
        if resp.dragged() {
            self.tower.cam.turn(resp.drag_delta());
        }
        if resp.hovered() {
            let s = ui.input(|i| i.smooth_scroll_delta().y);
            if s != 0.0 {
                self.tower.cam.scale((s * 0.002).exp());
            }
        }
        if resp.double_clicked() {
            self.tower.cam = Default::default();
        }
        let of = |l: Lit| l.color.map_or([0.0; 3], |c| [c.r(), c.g(), c.b()].map(|v| v as f32 / 255.0 * l.a));
        let lits: Vec<[f32; 3]> = match self.wiring.clone() {
            Some(wi) => {
                if wi.focus.is_some() {
                    self.moving = true;
                }
                Led::ALL
                    .map(|led| {
                        let Some(q) = Piece::of(led) else { return [0.0; 3] };
                        let i = Piece::ALL.iter().position(|x| *x == q).unwrap();
                        match wi.answers[i] {
                            _ if wi.focus == Some(q) && wi.answers[i].is_none() => [0.35 + 0.25 * (now * 4.0).sin() as f32; 3],
                            Some(a) => OUTPUTS.get(a).map_or([0.25; 3], |o| of(Lit { color: Some(rgb32(o.color)), a: 1.0 })),
                            None => [0.06; 3],
                        }
                    })
                    .to_vec()
            }
            None => Led::ALL.map(|led| of(self.lit_led(led, now))).to_vec(),
        };
        let cross = self.crossing.filter(|c| self.wiring.is_none() && c.1 == now).map(|c| c.0);
        self.tower.paint(&p, r, cross, |led| lits[Led::ALL.iter().position(|l| *l == led).unwrap()]);
        if self.wiring.is_none() {
            let y = r.bottom() - 15.0 - t.pad;
            let ready = self.snap(Part::Board.device_id()).is_some();
            let label = if self.cfg.tower.is_empty() { "Identificar conectores" } else { "Repetir la prueba" };
            if w::button(ui, &t, Pos2::new(r.left() + t.pad, y), false, None, label, Id::unique("conectores"), Btn::Plain, ready) {
                match self.blocked_by(Part::Board) {
                    Some(app) => self.say(format!("Cierra {app} para hacer la prueba")),
                    None => self.start_wiring(),
                }
            }
            if self.tower.cam.behind() {
                let x = r.left() + t.pad + w::button_width(&p, None, label) + 8.0;
                if w::button(ui, &t, Pos2::new(x, y), false, None, if self.tower.open { "Poner la tapa" } else { "Quitar la tapa" }, Id::unique("tapa"), Btn::Plain, true) {
                    self.tower.open = !self.tower.open;
                }
            }
            // Por dónde pasan los efectos que viajan.
            if self.current().effect.travels() {
                let seg = Rect::from_min_size(Pos2::new(r.right() - t.pad - 250.0, y - 17.0), Vec2::new(250.0, 34.0));
                if let Some(i) = w::seg(ui, &t, seg, &["De delante atrás", "En círculo"], Some(self.cfg.tower_circle as usize), Id::unique("recorrido"), 0, &[]) {
                    self.cfg.tower_circle = i == 1;
                    self.breath_dirty = true;
                    self.send_places();
                }
            }
        }
        let over = resp.hover_pos().filter(|_| !resp.dragged()).and_then(|at| Some((at, self.tower.cam.pick(r, at)?))).filter(|_| self.wiring.is_none());
        if let Some((at, led)) = over {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            let key = tower::key_of(&self.cfg, led);
            let part = key.and_then(tower::part_of);
            let name = match Piece::of(led).filter(|q| self.cfg.tower.contains_key(q.id())) {
                Some(_) => format!("{} · {}", led.name(), key.and_then(tower::output).map_or("no la controla Nexo", |o| o.name)),
                None => led.name().to_string(),
            };
            let half = w::text_width(&p, &name, 12.0, W::Semi) / 2.0 + 10.0;
            let c = Pos2::new(at.x.clamp(r.left() + half + 8.0, r.right() - half - 8.0), (at.y - 26.0).max(r.top() + 14.0));
            let tag = Rect::from_center_size(c, Vec2::new(2.0 * half, 24.0));
            p.rect_filled(tag, 8.0, Color32::from_rgb(0x34, 0x34, 0x3D));
            w::text(&p, tag.center(), Align2::CENTER_CENTER, &name, 12.0, W::Semi, t.t1);
            let zone = key.and_then(|k| part.into_iter().flat_map(|p| tower::zones(&self.cfg, p)).find(|z| *z == k));
            if let Some(part) = part.filter(|_| resp.clicked()) {
                self.pick(part, zone);
            }
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(if resp.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
        }
    }

    /// Al pasar el ratón por un aparato de Inicio salen dos iconos: su configuración y su iluminación.
    /// Si el ratón se queda quieto en uno, sale su nombre.
    fn home_actions(&mut self, ui: &egui::Ui, r: Rect) {
        const SIZE: f32 = 34.0;
        const WAIT: f64 = 0.8;
        let (p, t) = (ui.painter().clone(), self.t.clone());
        let scene = Scene::new(r, HOME_AIR);
        let now = ui.input(|i| i.time);
        let over = ui.input(|i| i.pointer.hover_pos()).filter(|q| ui.rect_contains_pointer(r) && r.contains(*q)).and_then(|q| scene.hit(q)).map(|i| i.part).or(self.pin_hover);
        for part in Part::ALL {
            let k = ui.ctx().animate_bool_with_time(Id::unique(("inicio", part.device_id())), over == Some(part) && self.modal.is_none(), 0.16);
            if k <= 0.0 {
                continue;
            }
            let spot = scene.spot(&part.into());
            let mut q = p.clone();
            q.set_opacity(k);
            let n = if Part::LIT.contains(&part) { 2 } else { 1 };
            // En el centro de la foto; en la mesa, sobre el tablero, sin tapar su nombre.
            let cy = if part == Part::Strip { spot.top() + 20.0 } else { spot.center().y - 15.0 };
            let step = SIZE + 10.0;
            for (i, (icon, label)) in [(w::I_GEAR, "Configuración"), (w::I_BULB, "Iluminación")].into_iter().take(n).enumerate() {
                let at = Pos2::new(spot.center().x + (i as f32 - (n - 1) as f32 / 2.0) * step, cy + 4.0 * (1.0 - k));
                let id = Id::unique(("inicio-ir", part.device_id(), i));
                let resp = ui.interact(Rect::from_center_size(at, Vec2::splat(SIZE)), id, Sense::click());
                let h = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
                q.circle_filled(at, SIZE / 2.0, Color32::from_rgba_unmultiplied(0x16, 0x16, 0x1B, 225));
                q.circle_filled(at, SIZE / 2.0, white(0.10 + 0.20 * h));
                w::text(&q, at, Align2::CENTER_CENTER, icon, 15.0, W::Icon, t.t1);
                let since = id.with("desde");
                let still = if resp.hovered() {
                    let from = ui.ctx().data_mut(|d| *d.get_temp_mut_or(since, now));
                    if now - from < WAIT {
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(WAIT - (now - from)));
                    }
                    now - from >= WAIT
                } else {
                    ui.ctx().data_mut(|d| d.remove::<f64>(since));
                    self.pin_hover == Some(part) && i == 0
                };
                let l = ui.ctx().animate_bool_with_time(id.with("nombre"), still, 0.16);
                if l > 0.0 {
                    let mut q = q.clone();
                    q.multiply_opacity(l);
                    let half = w::text_width(&q, label, 12.0, W::Semi) / 2.0 + 10.0;
                    let tag = Rect::from_center_size(at - Vec2::new(0.0, SIZE / 2.0 + 18.0), Vec2::new(2.0 * half, 24.0));
                    q.rect_filled(tag, 8.0, Color32::from_rgb(0x34, 0x34, 0x3D));
                    w::text(&q, tag.center(), Align2::CENTER_CENTER, label, 12.0, W::Semi, t.t1);
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && over == Some(part) {
                    if i == 0 {
                        self.open_device(part);
                    } else {
                        (self.sel, self.zone) = (Some(part), None);
                        self.sync_editor();
                        self.go(Page::Lights);
                    }
                }
            }
        }
    }

    fn sync_counts(&self) -> (usize, usize) {
        // Solo cuenta lo que se ve: un conector vacío no es nada.
        let ids: Vec<DeviceId> = self.lit_ids();
        let seen: Vec<DeviceId> = tower::slots(&self.cfg).into_iter().map(|s| DeviceId(s.zone.unwrap_or(s.part.device_id()).into())).filter(|i| ids.contains(i)).collect();
        (seen.iter().filter(|i| self.is_linked(i)).count(), seen.len())
    }

    // ------------------------------------------------------------------ Inicio

    pub(super) fn page_home(&mut self, ui: &mut egui::Ui, c: Rect, now: f64) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let sh = 150.0;
        let pad = t.pad;
        // Gráfica.
        let r = cell(&t, c, 0, 1, c.top(), sh);
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_MONITOR, "Gráfica");
        let g = "gpu-nvidia-0";
        let temp = self.sensor(g, "Temperatura");
        let usage = self.sensor(g, "Uso");
        big(&p, &t, Pos2::new(r.left() + pad, r.top() + pad + 34.0), &usage.map_or("—".into(), |v| format!("{v:.0}")), "%");
        meta(
            &p,
            &t,
            Pos2::new(r.left() + pad, r.bottom() - pad - 32.0),
            &[
                ("Temp.", fmt_sensor(SensorKind::TempC, temp)),
                ("Consumo", fmt_sensor(SensorKind::Watts, self.sensor(g, "Consumo"))),
                ("Vent.", fmt_sensor(SensorKind::Percent, self.sensor(g, "Ventilador"))),
            ],
            r.width() - 2.0 * pad,
        );
        // Procesador.
        let r = cell(&t, c, 1, 1, c.top(), sh);
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_CPU, "Procesador");
        let usage = self.sensor("cpu", "Uso total");
        big(&p, &t, Pos2::new(r.left() + pad, r.top() + pad + 34.0), &usage.map_or("—".into(), |v| format!("{v:.0}")), "%");
        if let Some(cpu) = self.snap("cpu") {
            let cores: Vec<f32> = cpu.sensors.iter().filter(|s| s.label.starts_with("Núcleo")).map(|s| s.value.unwrap_or(0.0)).collect();
            let n = cores.len().max(1) as f32;
            let area = Rect::from_min_max(Pos2::new(r.left() + pad + 80.0, r.top() + pad + 40.0), Pos2::new(r.right() - pad, r.top() + pad + 74.0));
            let bw = (area.width() - 3.0 * (n - 1.0)) / n;
            for (i, v) in cores.iter().enumerate() {
                let h = 6.0 + (area.height() - 6.0) * (v / 100.0).clamp(0.0, 1.0);
                let b = Rect::from_min_size(Pos2::new(area.left() + i as f32 * (bw + 3.0), area.bottom() - h), Vec2::new(bw, h));
                p.rect_filled(b, 2.0, white(0.25 + 0.6 * v / 100.0));
            }
        }
        let threads = self.snap("cpu").map_or(0, |s| s.sensors.iter().filter(|s| s.label.starts_with("Núcleo")).count());
        meta(
            &p,
            &t,
            Pos2::new(r.left() + pad, r.bottom() - pad - 32.0),
            &[
                ("Temp.", fmt_sensor(SensorKind::TempC, self.sensor("cpu", "Temperatura"))),
                ("Frecuencia", fmt_sensor(SensorKind::Mhz, self.sensor("cpu", "Frecuencia"))),
                ("Hilos", if threads > 0 { threads.to_string() } else { "—".into() }),
            ],
            r.width() - 2.0 * pad,
        );
        // Memoria de vídeo.
        let r = cell(&t, c, 2, 1, c.top(), sh);
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_CHIP, "Memoria de vídeo");
        let (used, total) = (self.sensor(g, "VRAM usada"), self.sensor(g, "VRAM total"));
        let total_txt = total.map_or("".into(), |v| format!("/ {:.0} GB", v / 1024.0));
        big(&p, &t, Pos2::new(r.left() + pad, r.top() + pad + 34.0), &used.map_or("—".into(), |v| es_num(v / 1024.0, 1)), &total_txt);
        if let (Some(u), Some(tt)) = (used, total) {
            w::bar(&p, Rect::from_min_size(Pos2::new(r.left() + pad, r.bottom() - pad - 6.0), Vec2::new(r.width() - 2.0 * pad, 6.0)), u / tt.max(1.0));
        }
        // Baterías.
        let r = cell(&t, c, 3, 1, c.top(), sh);
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_BATTERY, "Baterías");
        let mut y = r.top() + pad + 36.0;
        for (part, label, icon) in [(Part::Mouse, "Ratón", w::I_MOUSE), (Part::Ds4, "Mando", w::I_PAD), (Part::Head, "Cascos", w::I_HEAD)] {
            let v = self.battery_of(part).flatten();
            let col = if app::battery_look(v).1 { t.warn } else { t.t1 };
            w::text(&p, Pos2::new(r.left() + pad + 8.0, y + 12.0), Align2::CENTER_CENTER, icon, 13.0, W::Icon, t.t2);
            w::text(&p, Pos2::new(r.left() + pad + 26.0, y + 12.0), Align2::LEFT_CENTER, label, 13.0, W::Regular, t.t2);
            let txt = fmt_sensor(SensorKind::Percent, v.map(|c| c.pct as f32));
            crate::battery::draw(&p, Rect::from_min_size(Pos2::new(r.right() - pad - 72.0, y + 5.0), Vec2::new(28.0, 14.0)), v);
            w::text(&p, Pos2::new(r.right() - pad, y + 12.0), Align2::RIGHT_CENTER, txt, 13.0, W::Semi, col);
            y += 28.0;
        }

        // Tu equipo.
        let y2 = c.top() + sh + t.gap;
        let r = Rect::from_min_max(Pos2::new(c.left(), y2), Pos2::new(cell(&t, c, 0, 3, y2, 1.0).right(), c.bottom()));
        w::card(&p, &t, r, 0.0);
        w::text(&p, Pos2::new(r.left() + pad, r.top() + pad + 12.0), Align2::LEFT_CENTER, "Tu equipo", 14.0, W::Semi, t.t1);
        let scene_r = Rect::from_min_max(Pos2::new(r.left() + pad, r.top() + pad + 40.0), Pos2::new(r.right() - pad, r.bottom() - pad));
        let hit = self.scene(ui, scene_r, HOME_AIR, now, "scene-home", false).map(|i| i.part);
        self.home_actions(ui, scene_r);
        if let Some(part) = hit {
            self.open_device(part);
        }

        // Columna derecha.
        let col = cell(&t, c, 3, 1, y2, c.bottom() - y2);
        let disks: Vec<(String, String)> = self
            .devices
            .iter()
            .filter(|d| d.id.as_str().starts_with("disk-"))
            .map(|d| {
                let temp = d.sensors.iter().find(|s| s.label == "Temperatura").and_then(|s| s.value);
                let free = d.sensors.iter().find(|s| s.label == "Libre").and_then(|s| s.value);
                let v = match (temp, free) {
                    (Some(tc), _) => format!("{tc:.0} °C"),
                    (None, Some(f)) => format!("{f:.0} GB libres"),
                    _ => "—".into(),
                };
                (d.name.clone(), v)
            })
            .collect();
        let dh = pad * 2.0 + 32.0 + 40.0 * disks.len().max(1) as f32;
        let dr = Rect::from_min_size(col.min, Vec2::new(col.width(), dh));
        w::card(&p, &t, dr, 0.0);
        w::card_head(&p, &t, dr.min + Vec2::splat(pad), w::I_DRIVE, "Discos");
        if disks.is_empty() {
            w::text(&p, Pos2::new(dr.left() + pad, dr.top() + pad + 54.0), Align2::LEFT_CENTER, "Buscando…", 13.0, W::Regular, t.t3);
        }
        for (i, (name, v)) in disks.iter().enumerate() {
            let rr = Rect::from_min_size(Pos2::new(dr.left() + pad, dr.top() + pad + 32.0 + 40.0 * i as f32), Vec2::new(dr.width() - 2.0 * pad, 40.0));
            w::row(&p, &t, rr, w::I_DRIVE, name, v, t.t1, i == 0);
        }
        let mut y = dr.bottom() + t.gap;
        let removable = self.removable_at_startup();
        let names: Vec<&str> = removable.iter().filter_map(|i| startup::app(i)).map(|a| a.name).collect();
        let verb = if names.len() == 1 { "arranca" } else { "arrancan" };
        let stext = format!("{} {verb} con Windows y se puede quitar.", names.join(", "));
        let sh2 = pad * 2.0 + 34.0 + p.layout(stext.clone(), crate::theme::font(12.0, W::Regular), t.t2, col.width() - 2.0 * pad).size().y;
        // Lista de lo que toca actualizar: tantas filas como quepan, dejando sitio a «Arranque».
        let pending = self.pending_updates();
        let list = pending.as_deref().unwrap_or_default();
        let room = col.bottom() - y - if removable.is_empty() { 0.0 } else { sh2 + t.gap };
        let (shown, more) = fit_rows(list.len(), ((room - 2.0 * pad - 30.0) / 24.0).floor().max(1.0) as usize);
        let lines = (shown + (more > 0) as usize).max(1);
        let ur_h = pad * 2.0 + 30.0 + 24.0 * lines as f32;
        let ur = Rect::from_min_size(Pos2::new(col.left(), y), Vec2::new(col.width(), if removable.is_empty() { ur_h.max(col.bottom() - y) } else { ur_h }));
        let uresp = ui.interact(ur, Id::unique("home-updates"), Sense::click());
        w::card(&p, &t, ur, if uresp.hovered() { 1.0 } else { 0.0 });
        w::card_head(&p, &t, ur.min + Vec2::splat(pad), w::I_UPDATE, "Actualizaciones");
        if !list.is_empty() {
            w::tag(&p, &t, Pos2::new(ur.right() - pad, ur.top() + pad + 12.0), true, &list.len().to_string(), None, Tone::Warn);
        }
        let row_y = |i: usize| ur.top() + pad + 44.0 + 24.0 * i as f32;
        for (i, comp) in list.iter().take(shown).enumerate() {
            let state = "Nueva";
            w::text(&p, Pos2::new(ur.left() + pad + 8.0, row_y(i)), Align2::CENTER_CENTER, comp.icon, 13.0, W::Icon, t.t2);
            let sw = w::text(&p, Pos2::new(ur.right() - pad, row_y(i)), Align2::RIGHT_CENTER, state, 12.0, W::Regular, t.warn).width();
            w::text_fit(&p, Pos2::new(ur.left() + pad + 26.0, row_y(i)), Align2::LEFT_CENTER, comp.name, ur.width() - 2.0 * pad - 34.0 - sw, 13.0, W::Regular, t.t1);
        }
        let last = match (&pending, more) {
            (None, _) => "Leyendo versiones…".to_string(),
            (Some(l), _) if l.is_empty() => {
                let s = self.shared.lock().unwrap();
                let any = |f: fn(&Check) -> bool| s.updates.iter().flatten().any(|c| f(&c.check));
                if any(|c| *c == Check::Asking) { "Preguntando a las marcas…" } else if any(|c| matches!(c, Check::Unknown(_))) { "Nada nuevo que se sepa" } else { "Todo está al día" }.to_string()
            }
            (_, 0) => String::new(),
            (_, n) => format!("y {n} más"),
        };
        w::text(&p, Pos2::new(ur.left() + pad, row_y(shown)), Align2::LEFT_CENTER, last, 12.0, W::Regular, t.t2);
        if uresp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if uresp.clicked() {
            self.go(Page::Updates);
        }
        y = ur.bottom() + t.gap;
        if !removable.is_empty() && y + sh2 <= col.bottom() + 0.5 {
            let sr = Rect::from_min_max(Pos2::new(col.left(), y), col.max);
            let sresp = ui.interact(sr, Id::unique("home-startup"), Sense::click());
            w::card(&p, &t, sr, if sresp.hovered() { 1.0 } else { 0.0 });
            w::card_head(&p, &t, sr.min + Vec2::splat(pad), w::I_ROCKET, "Arranque");
            w::tag(&p, &t, Pos2::new(sr.right() - pad, sr.top() + pad + 12.0), true, &removable.len().to_string(), None, Tone::Warn);
            w::text_wrap(&p, Pos2::new(sr.left() + pad, sr.top() + pad + 34.0), &stext, sr.width() - 2.0 * pad, 12.0, t.t2);
            if sresp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if sresp.clicked() {
                self.go(Page::Settings);
            }
        }
    }

    // ------------------------------------------------------------- Iluminación

    pub(super) fn page_lights(&mut self, ui: &mut egui::Ui, c: Rect, now: f64) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let left = cell(&t, c, 0, 3, c.top(), c.height());
        let slots = tower::slots(&self.cfg);
        let rows = (slots.len() + 1).div_ceil(4) as f32;
        let tile_h = if rows > 2.0 { 56.0 } else { 64.0 };
        let vgap = if rows > 2.0 { 10.0 } else { t.gap };
        let tiles_h = tile_h * rows + vgap * (rows - 1.0);
        let sr = Rect::from_min_max(left.min, Pos2::new(left.right(), left.bottom() - tiles_h - t.gap));
        w::card(&p, &t, sr, 0.0);
        w::card_head(&p, &t, sr.min + Vec2::splat(t.pad), w::I_BULB, "Tu equipo");
        let scene_r = Rect::from_min_max(sr.min + Vec2::new(t.pad, t.pad + 40.0), sr.max - Vec2::splat(t.pad));
        let seg = Rect::from_min_size(Pos2::new(sr.center().x - 105.0, sr.top() + t.pad - 5.0), Vec2::new(210.0, 34.0));
        if let Some(i) = w::seg(ui, &t, seg, &["Aparatos", "Mi torre"], Some(self.tower_view as usize), Id::unique("vista-luces"), 0, &[]) {
            self.tower_view = i == 1;
            self.end_wiring(false);
        }
        if self.tower_view {
            self.tower_scene(ui, Rect::from_min_max(Pos2::new(sr.left() + 1.0, scene_r.top()), sr.max - Vec2::splat(1.0)), now);
        } else if let Some(i) = self.scene(ui, scene_r, 0.0, now, "scene-lights", true) {
            if Part::LIT.contains(&i.part) {
                self.pick(i.part, i.zone);
            } else {
                self.go(Page::Devices);
            }
        }
        // «Sincronizar todo», en la cabecera.
        let (linked, total) = self.sync_counts();
        let sx = sr.right() - t.pad - 40.0;
        let sy = sr.top() + t.pad + 12.0;
        w::text(&p, Pos2::new(sx - 12.0, sy), Align2::RIGHT_CENTER, "Sincronizar todo", 12.0, W::Regular, t.t2);
        let all = total > 0 && linked == total;
        if w::switch(ui, &t, Pos2::new(sx, sy - 11.0), all, Id::unique("syncall"), total > 0) {
            self.spread();
            let ids = self.lit_ids();
            for id in &ids {
                app::set_linked(&mut self.store, id, !all);
            }
            self.resend_all();
        }
        // Tiras de aparatos.
        let ty = sr.bottom() + t.gap;
        let tw = (left.width() - 3.0 * t.gap) / 4.0;
        let chosen = self.sel_id();
        for (i, slot) in std::iter::once(None).chain(slots.into_iter().map(Some)).enumerate() {
            let r = Rect::from_min_size(Pos2::new(left.left() + (i % 4) as f32 * (tw + t.gap), ty + (i / 4) as f32 * (tile_h + vgap)), Vec2::new(tw, tile_h));
            let resp = ui.interact(r, Id::unique(("tile", i)), Sense::click());
            let key = slot.as_ref().map(|s| s.zone.unwrap_or(s.part.device_id()));
            let on = chosen.as_ref().map(|c| c.as_str()) == key;
            w::card(&p, &t, r, if on { 1.0 } else if resp.hovered() { 0.6 } else { 0.0 });
            if on {
                w::selected_ring(&p, &t, r, t.r);
            }
            let (icon, name, (st, tone), lit, linked) = match &slot {
                None => (w::I_LINK, "Todos".to_string(), (format!("{linked} de {total} a la vez"), Tone::Plain), Lit { color: Some(rgb32(self.light_of(None).color)), a: 1.0 }, false),
                Some(s) => {
                    let (q, key) = (s.part, s.zone.unwrap_or(s.part.device_id()));
                    let id = DeviceId(key.into());
                    let icon = match s.name.as_str() {
                        "" | "Placa" | "Bomba" => info(q).icon,
                        "Soporte" => w::I_HOLDER,
                        _ => w::I_FAN,
                    };
                    let name = if s.name.is_empty() { info(q).short.to_string() } else { s.name.clone() };
                    (icon, name, self.light_status(q, &id), self.lit_key(q, key, key, now), self.is_linked(&id))
                }
            };
            let sw = Rect::from_min_size(Pos2::new(r.left() + 12.0, r.center().y - 18.0), Vec2::splat(36.0));
            let col = lit.color.unwrap_or(Color32::from_rgb(0x2A, 0x2A, 0x31));
            p.rect_filled(sw, 10.0, col.gamma_multiply(0.22));
            p.rect_stroke(sw, 10.0, Stroke::new(1.0, col.gamma_multiply(0.6)), egui::StrokeKind::Inside);
            match icon {
                w::I_FAN => fan_icon(&p, sw.center(), t.t1),
                w::I_HOLDER => {
                    // La gráfica y, debajo, la barra que la sujeta.
                    let s = Stroke::new(1.4, t.t1);
                    p.rect_stroke(Rect::from_center_size(sw.center() - Vec2::new(0.0, 2.5), Vec2::new(16.0, 7.0)), 1.5, s, egui::StrokeKind::Middle);
                    p.line_segment([sw.center() + Vec2::new(-8.0, 5.5), sw.center() + Vec2::new(8.0, 5.5)], Stroke::new(2.2, t.t1));
                }
                _ => {
                    w::text(&p, sw.center(), Align2::CENTER_CENTER, icon, 16.0, W::Icon, t.t1);
                }
            }
            // La cadenita dice si va con los demás; al pulsarla se une o se suelta.
            let chain = slot.as_ref().map(|s| DeviceId(s.zone.unwrap_or(s.part.device_id()).into()));
            if let Some(id) = &chain {
                let at = Rect::from_center_size(Pos2::new(r.right() - 19.0, r.center().y), Vec2::splat(28.0));
                let cr = ui.interact(at, Id::unique(("cadena", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let k = ui.ctx().animate_bool_with_time(cr.id.with("on"), linked, 0.16);
                let h = ui.ctx().animate_bool_with_time(cr.id.with("h"), cr.hovered(), 0.12);
                p.rect_filled(at, 9.0, white(0.03 + 0.09 * k + 0.08 * h));
                w::text(&p, at.center(), Align2::CENTER_CENTER, w::I_LINK, 12.0, W::Icon, t.t3.lerp_to_gamma(t.t1, k));
                if cr.clicked() {
                    self.spread();
                    app::set_linked(&mut self.store, id, !linked);
                    self.resend_all();
                    self.say(if linked { format!("{name}: ahora tiene su propio color") } else { format!("{name}: sincronizado con los demás") });
                }
            }
            let tx = sw.right() + 10.0;
            let maxw = r.right() - if chain.is_some() { 38.0 } else { 10.0 } - tx;
            w::text_fit(&p, Pos2::new(tx, r.center().y - 9.0), Align2::LEFT_CENTER, &name, maxw, 13.0, W::Semi, t.t1);
            w::text_fit(&p, Pos2::new(tx, r.center().y + 10.0), Align2::LEFT_CENTER, &st, maxw, 12.0, W::Regular, if tone == Tone::Warn { t.warn } else { t.t2 });
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                match slot {
                    Some(s) => self.pick(s.part, s.zone),
                    None => {
                        (self.sel, self.zone) = (None, None);
                        self.sync_editor();
                    }
                }
            }
        }
        self.editor(ui, cell(&t, c, 3, 1, c.top(), c.height()));
    }

    /// Prueba de conectores: para cada pieza se toca el color que se ve en el PC.
    fn wiring_panel(&mut self, ui: &egui::Ui, r: Rect) {
        let Some(mut wi) = self.wiring.clone() else { return };
        let (p, t) = (ui.painter().clone(), self.t.clone());
        w::card(&p, &t, r, 0.0);
        let (x0, x1) = (r.left() + t.pad, r.right() - t.pad);
        let mut y = r.top() + t.pad;
        w::text(&p, Pos2::new(x0, y + 12.0), Align2::LEFT_CENTER, "¿De qué color se ve?", 15.0, W::Semi, t.t1);
        y += 32.0;
        y = w::text_wrap(&p, Pos2::new(x0, y), "Mira tu PC y toca el color de cada pieza.", x1 - x0, 12.0, t.t2).bottom() + 18.0;
        wi.focus = None;
        const ROW: f32 = 66.0;
        let step = (x1 - x0 - 24.0) / OUTPUTS.len() as f32;
        // Sin la refrigeración activada, su color no se enciende.
        let cooler = self.snap(Part::Aio.device_id()).is_some() && config::allowed(&self.cfg.enabled, Part::Aio.device_id()) && self.blocked_by(Part::Aio).is_none();
        for (i, q) in Piece::ALL.into_iter().enumerate() {
            let row = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(x1 - x0, ROW));
            if ui.rect_contains_pointer(row) {
                wi.focus = Some(q);
            }
            w::text(&p, Pos2::new(x0, y + 8.0), Align2::LEFT_CENTER, q.name(), 13.0, W::Regular, t.t1);
            for k in 0..=OUTPUTS.len() {
                let c = Pos2::new(x0 + 12.0 + k as f32 * step, y + 36.0);
                let on = k < 4 || k == OUTPUTS.len() || cooler;
                let id = Id::unique(("conector", i, k));
                let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(28.0)), id, if on { Sense::click() } else { Sense::hover() });
                let h = ui.ctx().animate_bool_with_time(id.with("h"), on && resp.hovered(), 0.12);
                let sel = ui.ctx().animate_bool_with_time(id.with("s"), wi.answers[i] == Some(k), 0.16);
                let rad = 10.0 + h;
                match OUTPUTS.get(k) {
                    Some(o) => {
                        p.circle_filled(c, rad, rgb32(o.color).gamma_multiply(if on { 1.0 } else { 0.15 }));
                    }
                    None => {
                        let s = Stroke::new(1.5, t.t2);
                        p.circle_stroke(c, rad - 1.0, s);
                        p.line_segment([c + Vec2::new(-6.0, 6.0), c + Vec2::new(6.0, -6.0)], s);
                    }
                }
                if sel > 0.0 {
                    p.circle_stroke(c, rad + 3.5, Stroke::new(2.0, white(sel)));
                }
                if on && resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    wi.answers[i] = Some(k);
                }
            }
            y += ROW;
        }
        let c = Pos2::new(x0 + 12.0, y + 6.0);
        let s = Stroke::new(1.2, t.t2);
        p.circle_stroke(c, 7.0, s);
        p.line_segment([c + Vec2::new(-4.5, 4.5), c + Vec2::new(4.5, -4.5)], s);
        w::text(&p, Pos2::new(x0 + 28.0, y + 6.0), Align2::LEFT_CENTER, "Otro color, o apagada", 12.0, W::Regular, t.t2);
        let by = r.bottom() - t.pad - 15.0;
        let done = wi.done();
        let left = wi.answers.iter().filter(|a| a.is_none()).count();
        self.wiring = Some(wi);
        if !done {
            w::text(&p, Pos2::new(x0, by - 32.0), Align2::LEFT_CENTER, if left == 1 { "Falta 1 pieza".into() } else { format!("Faltan {left} piezas") }, 12.0, W::Regular, t.t2);
        }
        if w::button(ui, &t, Pos2::new(x0, by), false, None, "Guardar", Id::unique("conector-ok"), Btn::Strong, done) {
            self.end_wiring(true);
        }
        if w::button(ui, &t, Pos2::new(x1, by), true, None, "Cancelar", Id::unique("conector-no"), Btn::Plain, true) {
            self.end_wiring(false);
        }
    }

    fn editor(&mut self, ui: &mut egui::Ui, r: Rect) {
        if self.wiring.is_some() {
            return self.wiring_panel(ui, r);
        }
        let p = ui.painter().clone();
        let t = self.t.clone();
        w::card(&p, &t, r, 0.0);
        let pad = t.pad;
        let (x0, x1) = (r.left() + pad, r.right() - pad);
        let width = x1 - x0;
        // Si no cabe todo (ventana baja, efecto con muchas barras), el panel se desplaza.
        let view = r.shrink2(Vec2::new(0.0, 8.0));
        let off = self.scrolled(ui, Rect::from_min_max(view.min, Pos2::new(r.right() - 16.0, view.bottom())), self.editor_h);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        child.set_clip_rect(view);
        let ui = &mut child;
        let p = ui.painter().clone();
        let mut y = r.top() + pad - off;
        let linked = self.sel_id().is_some_and(|id| self.is_linked(&id));
        let (title, tag) = match self.sel {
            None => ("Todos".to_string(), format!("{} luces", self.sync_counts().1)),
            Some(part) => (self.sel_name().unwrap_or_else(|| info(part).short.into()), if linked { "Sinc.".into() } else { "Propio".into() }),
        };
        w::text(&p, Pos2::new(x0, y + 12.0), Align2::LEFT_CENTER, &title, 15.0, W::Semi, t.t1);
        w::tag(&p, &t, Pos2::new(x1, y + 12.0), true, &tag, None, Tone::Plain);
        y += 30.0;
        // Aviso o explicación, y su botón si lo hay.
        let mut actions: Vec<(String, u8)> = vec![];
        let (sub, warn) = match self.sel {
            None => ("Color común de las luces sincronizadas".to_string(), false),
            Some(part) if OPT_IN.contains(&part.device_id()) && !config::allowed(&self.cfg.enabled, part.device_id()) => {
                actions.push(("Activar luces".into(), 0));
                ("Desactivado hasta que lo actives: es la primera vez que Nexo le manda luces.".to_string(), true)
            }
            Some(part) => match self.blocked_by(part) {
                Some(app) => {
                    if closable(app) {
                        actions.push((format!("Cerrar {}", short_app(app)), 2));
                    }
                    if startup_id_for(app).is_some() {
                        actions.push(("Quitar del inicio".into(), 1));
                    }
                    (format!("Cierra {app} para controlarla desde aquí"), true)
                }
                None if self.snap(part.device_id()).is_none() => ("No se ha encontrado. Los colores se guardan para cuando aparezca.".into(), true),
                None if linked => ("Si lo cambias, cambian todos los sincronizados".into(), false),
                None => ("Tiene su propio color".into(), false),
            },
        };
        let sr = w::text_wrap(&p, Pos2::new(x0, y), &sub, width, 12.0, if warn { t.warn } else { t.t2 });
        y = sr.bottom() + 10.0;
        let busy = self.shared.lock().unwrap().busy;
        let mut bx = x0;
        for (i, (label, what)) in actions.iter().enumerate() {
            let kind = if i == 0 { Btn::Strong } else { Btn::Plain };
            let clicked = w::button(ui, &t, Pos2::new(bx, y + 15.0), false, None, label, Id::unique(("ed-action", i)), kind, !busy);
            bx += w::button_width(&p, None, label) + 8.0;
            if clicked {
                let part = self.sel.unwrap();
                match what {
                    0 => self.modal = Some(Modal::Enable(part)),
                    2 => {
                        let ctx = ui.ctx().clone();
                        self.close_official(&ctx, part);
                    }
                    _ => {
                        if let Some(id) = self.blocked_by(part).and_then(startup_id_for) {
                            self.modal = Some(Modal::StartupOff(vec![id]));
                        }
                    }
                }
            }
        }
        if !actions.is_empty() {
            y += 40.0;
        }
        // Barras de la animación; no salen si el aparato elegido se anima solo.
        let ours = self.sel.is_none_or(|part| self.snap(part.device_id()).is_none_or(|d| d.effects.contains(&Effect::Wave)));
        let bars = match self.current().effect {
            Effect::Static | Effect::Off => 0,
            _ if !ours => 0,
            Effect::Breathing | Effect::Heartbeat => 3,
            _ => 1,
        };
        // Lo de abajo tiene alto fijo; el cuadro de color se queda con el resto.
        let link_h = if self.sel.is_some() { 44.0 + 12.0 } else { 40.0 + 8.0 };
        let beat_h = if bars > 0 && self.keyboard_beats(self.current().effect) { BEAT_H } else { 0.0 };
        let below = 12.0 + 12.0 + 14.0 + 36.0 + 14.0 + 18.0 + 14.0 + FX_H + 14.0 + 40.0 + link_h + if bars > 0 { 44.0 + 4.0 } else { 0.0 } + if bars > 1 { 44.0 } else { 0.0 } + beat_h;
        let sv_h = (r.bottom() - pad - below - (y + off) - 6.0).clamp(90.0, 180.0);
        let bottom = (y + sv_h + below + 6.0).max(r.bottom() - pad - off);
        self.editor_h = bottom + off + pad - r.top() - 16.0;
        let sv = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(width, sv_h));
        let hue = Rect::from_min_size(Pos2::new(x0, sv.bottom() + 12.0), Vec2::new(width, 12.0));
        if colour_picker(ui, sv, hue, &mut self.hsv, "luces").0 {
            self.edit_hsv();
        }
        y = hue.bottom() + 14.0;
        // Muestra y código.
        let cur = self.current();
        let prev = Rect::from_min_size(Pos2::new(x0, y), Vec2::splat(36.0));
        let pc = rgb32(cur.color);
        p.add(egui::epaint::RectShape::filled(prev.expand(4.0), 12.0, pc.gamma_multiply(0.35)).with_blur_width(16.0));
        p.rect_filled(prev, 10.0, pc);
        p.rect_stroke(prev, 10.0, Stroke::new(1.0, white(0.2)), egui::StrokeKind::Inside);
        let field = Rect::from_min_max(Pos2::new(prev.right() + 8.0, y), Pos2::new(x1, y + 36.0));
        p.rect_filled(field, 10.0, black(0.25));
        p.rect_stroke(field, 10.0, Stroke::new(1.0, white(0.08)), egui::StrokeKind::Inside);
        let te = ui.put(
            field.shrink2(Vec2::new(10.0, 0.0)),
            egui::TextEdit::singleline(&mut self.hex).font(crate::theme::font(14.0, W::Regular)).frame(egui::Frame::NONE).align(egui::Align2::LEFT_CENTER).char_limit(7),
        );
        if te.lost_focus() {
            let txt = self.hex.trim().to_string();
            let txt = if txt.starts_with('#') { txt } else { format!("#{txt}") };
            match Rgb::from_hex(&txt) {
                Ok(c) => {
                    let (hh, ss, vv) = crate::theme::rgb_to_hsv(c);
                    self.hsv = [if ss > 0.0 { hh } else { self.hsv[0] }, ss, vv];
                    self.edit_hsv();
                }
                Err(_) => self.hex = cur.color.to_hex(),
            }
        }
        y += 36.0 + 14.0;
        // Colores rápidos.
        let colors: Vec<Color32> = PRESETS.iter().map(|c| rgb32(*c)).collect();
        let gap = (width - 18.0 * 8.0) / 7.0;
        if let Some(i) = w::swatches(ui, Pos2::new(x0, y + 9.0), 18.0, gap, &colors, Id::unique("ps")) {
            let (hh, ss, vv) = crate::theme::rgb_to_hsv(PRESETS[i]);
            self.hsv = [if ss > 0.0 { hh } else { self.hsv[0] }, ss, vv];
            self.edit_hsv();
        }
        y += 18.0 + 14.0;
        // Efecto.
        self.fx_button(ui, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(width, FX_H)), cur);
        y += FX_H + 14.0;
        // Brillo.
        w::text(&p, Pos2::new(x0, y + 6.0), Align2::LEFT_CENTER, "Brillo", 12.0, W::Regular, t.t2);
        w::text(&p, Pos2::new(x1, y + 6.0), Align2::RIGHT_CENTER, format!("{}%", cur.brightness), 12.0, W::Semi, t.t1);
        if let Some(b) = w::slider(ui, Rect::from_min_size(Pos2::new(x0 + 9.0, y + 22.0), Vec2::new(width - 18.0, 14.0)), cur.brightness as f32, 0.0, 100.0, 1.0, Id::unique("br"), true) {
            let mut l = cur;
            l.brightness = b as u8;
            if l.effect == Effect::Off && b > 0.0 {
                l.effect = Effect::Static;
            }
            self.edit(l);
        }
        // Animación: velocidad, y en respirar y latido hasta dónde se apaga y se enciende.
        if bars > 0 {
            let mut b = hub_core::anim::Breath::new(self.cfg.breath_min, self.cfg.breath_max);
            let before = (b, self.player.tuning.speed_of(cur.effect));
            let mut speed = before.1;
            for i in 0..bars {
                // La velocidad ocupa una fila; el mínimo y el máximo comparten la siguiente.
                let yy = y + if i == 0 { 48.0 } else { 92.0 };
                let hw = (width - 16.0) / 2.0;
                let (x0, x1) = match i {
                    0 => (x0, x1),
                    1 => (x0, x0 + hw),
                    _ => (x1 - hw, x1),
                };
                let (label, v, lo, hi, step) = match i {
                    0 => ("Velocidad", speed, anim::SPEED_MIN, anim::SPEED_MAX, 5.0),
                    1 => ("Baja a", b.min as u16, 0, 100, 1.0),
                    _ => ("Sube a", b.max as u16, 0, 100, 1.0),
                };
                w::text(&p, Pos2::new(x0, yy + 6.0), Align2::LEFT_CENTER, label, 12.0, W::Regular, t.t2);
                w::text(&p, Pos2::new(x1, yy + 6.0), Align2::RIGHT_CENTER, format!("{v}%"), 12.0, W::Semi, t.t1);
                let sr = Rect::from_min_size(Pos2::new(x0 + 9.0, yy + 22.0), Vec2::new(x1 - x0 - 18.0, 14.0));
                if let Some(n) = w::slider(ui, sr, v as f32, lo as f32, hi as f32, step, Id::unique(("anima", i)), true) {
                    match i {
                        0 => speed = n as u16,
                        // El que se mueve empuja al otro: el mínimo nunca queda por encima del máximo.
                        1 => b = anim::Breath { min: n as u8, max: b.max.max(n as u8) },
                        _ => b = anim::Breath::new(b.min.min(n as u8), n as u8),
                    }
                }
            }
            if (b, speed) != before {
                (self.cfg.breath_min, self.cfg.breath_max) = (b.min, b.max);
                if speed != before.1 {
                    // Velocidad a mano: deja de seguir al teclado.
                    self.cfg.anim_beat.remove(cur.effect.id());
                    self.beat = None;
                    self.cfg.anim_speed.insert(cur.effect.id().into(), speed);
                }
                self.player.tuning = self.cfg.tuning();
                let _ = self.tx.send(Cmd::Anim(self.cfg.tuning()));
                self.breath_dirty = true;
            }
        }
        if beat_h > 0.0 {
            let top = y + 48.0 + if bars > 1 { 88.0 } else { 44.0 };
            self.beat_box(ui, Rect::from_min_size(Pos2::new(x0, top), Vec2::new(width, BEAT_H - 10.0)), cur.effect);
        }
        // Cambio suave, para todos a la vez.
        if self.sel.is_none() {
            let yy = bottom - 40.0;
            let secs = self.cfg.fade_ms as f32 / 1000.0;
            let txt = if self.cfg.fade_ms == 0 { "De golpe".into() } else { format!("{} s", es_num(secs, 1)) };
            w::text(&p, Pos2::new(x0, yy + 6.0), Align2::LEFT_CENTER, "Cambio suave", 12.0, W::Regular, t.t2);
            w::text(&p, Pos2::new(x1, yy + 6.0), Align2::RIGHT_CENTER, txt, 12.0, W::Semi, t.t1);
            let sr = Rect::from_min_size(Pos2::new(x0 + 9.0, yy + 22.0), Vec2::new(width - 18.0, 14.0));
            if let Some(v) = w::slider(ui, sr, secs, 0.0, hub_core::fade::MAX_MS as f32 / 1000.0, 0.1, Id::unique("suave"), true) {
                self.cfg.fade_ms = (v * 10.0).round() as u32 * 100;
                self.player.tuning = self.cfg.tuning();
                let _ = self.tx.send(Cmd::Anim(self.cfg.tuning()));
                self.breath_dirty = true;
            }
        }
        if self.breath_dirty && !ui.input(|i| i.pointer.any_down()) {
            self.breath_dirty = false;
            if let Err(e) = self.cfg.save(&self.dir) {
                self.say(format!("No se han podido guardar los ajustes: {e}"));
            }
        }
        // Sincronizado con los demás.
        if let Some(id) = self.sel_id() {
            let lr = Rect::from_min_max(Pos2::new(x0, bottom - 44.0), Pos2::new(x1, bottom));
            w::tile(&p, lr, t.r2);
            w::text(&p, Pos2::new(lr.left() + 20.0, lr.center().y), Align2::CENTER_CENTER, w::I_LINK, 14.0, W::Icon, t.t2);
            w::text_fit(&p, Pos2::new(lr.left() + 36.0, lr.center().y), Align2::LEFT_CENTER, "Con los demás", lr.width() - 36.0 - 64.0, 12.0, W::Regular, t.t1);
            if w::switch(ui, &t, Pos2::new(lr.right() - 12.0 - 40.0, lr.center().y - 11.0), linked, Id::unique("linksw"), true) {
                self.spread();
                app::set_linked(&mut self.store, &id, !linked);
                self.resend_all();
            }
        }
    }

    /// ¿Está el teclado animándose solo con este efecto a la vez que los demás?
    fn keyboard_beats(&self, e: Effect) -> bool {
        let kb = Part::Kb.device_id();
        matches!(e, Effect::Breathing | Effect::ColorCycle)
            && config::allowed(&self.cfg.enabled, kb)
            && self.snap(kb).is_some_and(|s| !s.effects.contains(&Effect::Wave))
            && self.light_of(Some(Part::Kb)).effect == e
    }

    /// Coger el compás del teclado: se pulsa cada vez que llega a su punto álgido.
    fn beat_box(&mut self, ui: &mut egui::Ui, r: Rect, e: Effect) {
        let (p, t) = (ui.painter().clone(), self.t.clone());
        let saved = self.cfg.anim_beat.get(e.id()).map(|ms| *ms as f64 / 1000.0);
        if self.beat.as_ref().is_none_or(|b| b.0 != e) {
            self.beat = Some((e, hub_core::beat::Beat::known(saved)));
        }
        let missing = self.beat.as_ref().map_or(0, |b| b.1.missing());
        let resp = ui.interact(r, Id::unique("beat"), Sense::click());
        let down = resp.hovered() && ui.input(|i| i.pointer.primary_pressed());
        w::tile(&p, r, t.r2);
        if resp.hovered() {
            p.rect_filled(r, t.r2, white(if resp.is_pointer_button_down_on() { 0.12 } else { 0.05 }));
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        w::text_fit(&p, Pos2::new(r.left() + 12.0, r.top() + 17.0), Align2::LEFT_CENTER, "Seguir al teclado", r.width() - 44.0, 13.0, W::Semi, t.t1);
        let state = if missing == 0 { saved.map_or(String::new(), |s| format!("{} s", es_num(s as f32, 1))) } else { format!("{}/{}", hub_core::beat::TAPS - missing, hub_core::beat::TAPS) };
        w::text(&p, Pos2::new(r.right() - 12.0, r.top() + 17.0), Align2::RIGHT_CENTER, state, 12.0, W::Semi, t.t2);
        let when = if e == Effect::Breathing { "esté a tope de luz" } else { "se ponga rojo" };
        let hint = if missing == 0 { format!("¿Desfasado? Pulsa cuando {when}") } else { format!("Pulsa cada vez que {when}") };
        w::text_wrap(&p, Pos2::new(r.left() + 12.0, r.top() + 31.0), &hint, r.width() - 24.0, 12.0, t.t2);
        if down {
            // Al bajar el botón, no al soltarlo: el momento importa.
            let now = self.beat_clock.elapsed().as_secs_f64();
            let Some((_, b)) = self.beat.as_mut() else { return };
            if let Some((period, peak)) = b.tap(now) {
                self.cfg.anim_beat.insert(e.id().into(), (period * 1000.0).round() as u32);
                self.player.tuning = self.cfg.tuning();
                self.player.align(e, now - peak);
                let _ = self.tx.send(Cmd::Anim(self.cfg.tuning()));
                let _ = self.tx.send(Cmd::Align(e, self.beat_clock + std::time::Duration::from_secs_f64(peak.max(0.0))));
                self.breath_dirty = true;
            }
        }
    }

    // ------------------------------------------------------------ Dispositivos

    fn scrolled(&mut self, ui: &egui::Ui, c: Rect, content_h: f32) -> f32 {
        let max = (content_h - c.height()).max(0.0);
        if ui.rect_contains_pointer(c) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        if let Some(v) = self.pin_scroll {
            self.scroll = v;
        }
        self.scroll = self.scroll.clamp(0.0, max);
        if max > 0.0 {
            // Barra de desplazamiento fina.
            let k = c.height() / content_h;
            let h = (c.height() * k).max(30.0);
            let y = c.top() + (c.height() - h) * (self.scroll / max);
            ui.painter().rect_filled(Rect::from_min_size(Pos2::new(c.right() + 8.0, y), Vec2::new(3.0, h)), 2.0, white(0.18));
        }
        self.scroll
    }

    pub(super) fn page_devices(&mut self, ui: &mut egui::Ui, c: Rect, now: f64) {
        if let Some(part) = self.device_open {
            return self.device_screen(ui, c, part, now);
        }
        let t = self.t.clone();
        let half = (c.width() - t.gap) / 2.0;
        let (perf_h, card_h, head_h) = (176.0, self.t.pad * 2.0 + 96.0 + 14.0 + 28.0 * CARD_ROWS as f32 + 14.0 + 30.0, 30.0);
        let groups: [(&str, &[Part]); 3] = [("TORRE", &[Part::Gpu, Part::Board, Part::Ram, Part::Aio]), ("PERIFÉRICOS", &[Part::Kb, Part::Mouse, Part::Head, Part::Ds4]), ("ESCRITORIO", &[Part::Strip])];
        let total = perf_h + groups.iter().map(|g| t.gap + head_h + g.1.len().div_ceil(2) as f32 * (card_h + t.gap) - t.gap).sum::<f32>();
        let off = self.scrolled(ui, c, total);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(c));
        child.set_clip_rect(c.expand2(Vec2::new(30.0, 0.0)));
        self.performance(&child, c, c.top() - off, perf_h);
        let mut y = c.top() - off + perf_h + t.gap;
        for (title, parts) in groups {
            w::text(child.painter(), Pos2::new(c.left() + 2.0, y + 12.0), Align2::LEFT_CENTER, title, 11.0, W::Semi, t.t2);
            y += head_h;
            for pair in parts.chunks(2) {
                for (k, part) in pair.iter().enumerate() {
                    let r = Rect::from_min_size(Pos2::new(c.left() + k as f32 * (half + t.gap), y), Vec2::new(half, card_h));
                    if r.bottom() > c.top() - 40.0 && r.top() < c.bottom() + 40.0 {
                        self.device_card(&mut child, *part, r, now);
                    }
                }
                y += card_h + t.gap;
            }
        }
    }

    /// Fila de rendimiento, como el Administrador de tareas: último minuto de cada cosa.
    fn performance(&self, ui: &egui::Ui, c: Rect, y: f32, h: f32) {
        let p = ui.painter().clone();
        let t = &self.t;
        let pad = t.pad;
        let g = "gpu-nvidia-0";
        let gib = |v: f32| es_num(v, 1);
        let ram_total = self.sensor("cpu", "Memoria total");
        let vram_total = self.sensor(g, "VRAM total");
        let mut cpu_sub = fmt_sensor(SensorKind::Mhz, self.sensor("cpu", "Frecuencia"));
        if let Some(v) = self.sensor("cpu", "Temperatura") {
            cpu_sub = format!("{cpu_sub} · {v:.0} °C");
        }
        let cards: [(&str, &str, &str, Option<String>, String, f32); 4] = [
            ("cpu", w::I_CPU, "Procesador", self.sensor("cpu", "Uso total").map(|v| format!("{v:.0}%")), cpu_sub, 100.0),
            (
                "ram",
                w::I_CHIP,
                "Memoria",
                self.sensor("cpu", "Memoria usada").map(|v| format!("{} GB", gib(v))),
                ram_total.map_or("—".into(), |tt| format!("de {:.0} GB", tt)),
                ram_total.unwrap_or(16.0),
            ),
            ("gpu", w::I_MONITOR, "Gráfica", self.sensor(g, "Uso").map(|v| format!("{v:.0}%")), fmt_sensor(SensorKind::TempC, self.sensor(g, "Temperatura")), 100.0),
            (
                "vram",
                w::I_CHIP,
                "Memoria de vídeo",
                self.sensor(g, "VRAM usada").map(|v| format!("{} GB", gib(v / 1024.0))),
                vram_total.map_or("—".into(), |tt| format!("de {:.0} GB", tt / 1024.0)),
                vram_total.unwrap_or(12288.0),
            ),
        ];
        for (i, (key, icon, title, value, sub, max)) in cards.iter().enumerate() {
            let r = cell(t, c, i, 1, y, h);
            if r.bottom() < c.top() || r.top() > c.bottom() {
                continue;
            }
            w::card(&p, t, r, 0.0);
            w::card_head(&p, t, r.min + Vec2::splat(pad), icon, title);
            let vr = w::text(&p, Pos2::new(r.left() + pad, r.top() + pad + 32.0), Align2::LEFT_TOP, value.as_deref().unwrap_or("—"), 22.0, W::Display, t.t1);
            w::text(&p, Pos2::new(vr.right() + 6.0, vr.bottom() - 4.0), Align2::LEFT_BOTTOM, sub, 12.0, W::Regular, t.t2);
            let gr = Rect::from_min_max(Pos2::new(r.left() + pad, vr.bottom() + 10.0), Pos2::new(r.right() - pad, r.bottom() - pad));
            graph(&p, t, gr, &self.hist.get(key), *max, 60);
        }
    }

    fn device_rows(&self, part: Part) -> Vec<(String, String, Color32)> {
        let t = &self.t;
        let mut rows = vec![];
        let src = if part == Part::Gpu { "gpu-nvidia-0" } else { part.device_id() };
        if let Some(s) = self.snap(src) {
            let wanted: &[&str] = match part {
                Part::Gpu => &["Temperatura", "Reloj gráfico", "Reloj memoria", "Consumo"],
                _ => &[],
            };
            for sn in &s.sensors {
                if (wanted.is_empty() && sn.label != "Batería" && sn.label != hub_core::battery::CHARGING) || wanted.contains(&sn.label.as_str()) {
                    rows.push((sn.label.clone(), fmt_sensor(sn.kind, sn.value), t.t1));
                }
            }
        }
        if let Some(b) = self.battery_of(part) {
            let col = if app::battery_look(b).1 { t.warn } else { t.t1 };
            let pct = fmt_sensor(SensorKind::Percent, b.map(|c| c.pct as f32));
            rows.push(("Batería".into(), if b.is_some_and(|c| c.charging && c.pct < 100) { format!("Cargando · {pct}") } else { pct }, col));
        }
        if Part::LIT.contains(&part) {
            let (st, tone) = self.part_status(part);
            let st = match self.blocked_by(part) {
                Some(app) => format!("Cierra {app}"),
                None => st,
            };
            rows.insert(0, ("Luces".into(), st, if tone == Tone::Warn { t.warn } else { t.t1 }));
        }
        if part == Part::Ram {
            if let Some(m) = self.shared.lock().unwrap().ram.as_deref() {
                rows.extend(hub_system::memory::summary(m).into_iter().map(|(k, v)| (k, v, t.t1)));
            }
        }
        if part == Part::Strip {
            rows.push(("Conexión".into(), "Wi-Fi de casa".into(), t.t1));
        }
        if part == Part::Board {
            rows.push(("Procesador".into(), "Ryzen 5 5600X".into(), t.t1));
        }
        if part == Part::Head {
            rows.push(("Ecualizador".into(), "En G HUB".into(), t.t1));
        }
        if part == Part::Aio {
            let mode = self.snap(part.device_id()).and_then(|s| s.settings.first()).and_then(|s| match &s.value {
                SettingValue::Choice(v) if !v.is_empty() => Some(v.clone()),
                _ => None,
            });
            let who = if self.blocked_by(part).is_some() { "L-Connect".into() } else { mode.unwrap_or("Lo último guardado".into()) };
            rows.push(("Velocidad".into(), who, t.t1));
        }
        rows
    }

    /// Batería del aparato, si la tiene (dentro, `None` si no se ha podido leer).
    fn battery_of(&self, part: Part) -> Option<Option<hub_core::battery::Charge>> {
        if !matches!(part, Part::Mouse | Part::Head | Part::Ds4) {
            return None;
        }
        Some(match self.pin_battery {
            Some(v) => Some(hub_core::battery::Charge::new(v as u8, self.pin_charging)),
            None => self.snap(part.device_id()).and_then(|s| hub_core::battery::Charge::from_sensors(&s.sensors)),
        })
    }

    /// Etiquetas de estado de un aparato.
    fn device_tags(&self, part: Part) -> Vec<(String, Tone)> {
        let mut tags: Vec<(String, Tone)> = vec![];
        match self.snap(part.device_id()) {
            None if part == Part::Ram => tags.push(("Instalada".into(), Tone::Ok)),
            None => tags.push((if self.detecting { "Buscando…".into() } else { "No detectado".into() }, Tone::Plain)),
            Some(s) => {
                match s.status {
                    DeviceStatus::Blocked(_) => tags.push(("Bloqueada".into(), Tone::Warn)),
                    // Dormido por no usarlo: se sabe su batería, pero no contesta hasta que se mueva.
                    DeviceStatus::Disconnected if part == Part::Mouse && self.battery_of(part).flatten().is_some() => tags.push(("En reposo".into(), Tone::Plain)),
                    DeviceStatus::Disconnected => tags.push(("Desconectado".into(), Tone::Plain)),
                    DeviceStatus::Ok => tags.push(("Conectado".into(), Tone::Ok)),
                }
            }
        }
        if OPT_IN.contains(&part.device_id()) && !config::allowed(&self.cfg.enabled, part.device_id()) {
            tags.push(("Luces desactivadas".into(), Tone::Plain));
        }
        tags
    }

    /// Versión instalada (con la nueva si la hay), si hay una nueva y su fila de «Actualizaciones».
    fn version_of(&self, part: Part) -> (String, bool, Option<Component>) {
        let upd = self.shared.lock().unwrap().updates.as_deref().and_then(|u| update_for(part, u).cloned());
        let newer = upd.as_ref().and_then(|c| if let Check::New(l) = &c.check { Some(l.clone()) } else { None });
        let ver = upd.as_ref().map(|c| c.version.clone());
        let ver = match (part, ver) {
            (Part::Ds4 | Part::Ram, _) => "Sin actualizaciones".to_string(),
            (Part::Strip, _) => "En Govee Home".to_string(),
            (Part::Board, Some(v)) => format!("BIOS {v}"),
            (Part::Gpu, Some(v)) => format!("Controlador {v}"),
            (_, Some(v)) => v,
            (_, None) => "—".into(),
        };
        let ver = match &newer {
            Some(l) => format!("{ver} → nueva {l}"),
            None => ver,
        };
        (ver, newer.is_some(), upd)
    }

    fn device_card(&mut self, ui: &mut egui::Ui, part: Part, r: Rect, now: f64) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let pad = t.pad;
        let inf = info(part);
        w::card(&p, &t, r, 0.0);
        let photo = Rect::from_min_size(r.min + Vec2::splat(pad), Vec2::new(132.0, 96.0));
        p.rect_filled(photo, 14.0, black(0.2));
        p.add(egui::epaint::RectShape::filled(Rect::from_min_size(photo.min, Vec2::new(photo.width(), photo.height() * 0.6)), 14.0, white(0.04)).with_blur_width(24.0));
        p.rect_stroke(photo, 14.0, Stroke::new(1.0, white(0.06)), egui::StrokeKind::Inside);
        match self.photo(ui.ctx(), part) {
            Some(tex) => {
                // Un píxel de la foto = un píxel de pantalla, y encajada en la rejilla: así no se emborrona.
                let k = ui.ctx().pixels_per_point();
                let s = tex.resolution_vec2() / k;
                let min = photo.center() - s / 2.0;
                let img = Rect::from_min_size(Pos2::new((min.x * k).round() / k, (min.y * k).round() / k), s);
                if part == Part::Board {
                    // La foto de MSI trae un hueco donde va el disipador del chipset: es su zona de luz.
                    // Se pinta detrás, oscuro y teñido con el color actual, como hace MSI Center.
                    if let Some(hole) = self.board_hole {
                        art::board_hole(&p, img, self.lit_for(part, now), hole);
                    }
                }
                p.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let lit = self.lit_for(part, now);
                art::draw(&p, part, photo.shrink2(Vec2::new(10.0, 8.0)), lit, 0.2);
            }
        }
        let tx = photo.right() + 16.0;
        let tw = r.right() - pad - tx;
        w::text_fit(&p, Pos2::new(tx, photo.top() + 14.0), Align2::LEFT_CENTER, inf.full, tw, 15.0, W::Semi, t.t1);
        w::text(&p, Pos2::new(tx, photo.top() + 34.0), Align2::LEFT_CENTER, inf.short, 12.0, W::Regular, t.t2);
        let mut x = tx;
        for (s, tone) in &self.device_tags(part) {
            x = w::tag(&p, &t, Pos2::new(x, photo.top() + 66.0), false, s, None, *tone).right() + 6.0;
        }
        // Datos.
        let mut y = photo.bottom() + 16.0;
        // Los relojes se ven en su pantalla: aquí caben los mismos datos en todas las tarjetas.
        for (k, v, col) in self.device_rows(part).into_iter().filter(|r| !r.0.starts_with("Reloj")).take(CARD_ROWS) {
            w::text(&p, Pos2::new(r.left() + pad, y + 14.0), Align2::LEFT_CENTER, &k, 13.0, W::Regular, t.t2);
            w::text_fit(&p, Pos2::new(r.right() - pad, y + 14.0), Align2::RIGHT_CENTER, &v, r.width() * 0.55, 13.0, W::Semi, col);
            if let (true, Some(b)) = (k == "Batería", self.battery_of(part)) {
                let bx = r.right() - pad - w::text_width(&p, &v, 13.0, W::Semi) - 10.0;
                crate::battery::draw(&p, Rect::from_min_size(Pos2::new(bx - 30.0, y + 7.0), Vec2::new(30.0, 14.0)), b);
            }
            y += 28.0;
        }
        // Pie: versión y botones.
        let fy = r.bottom() - pad - 15.0;
        w::hline(&p, &t, r.left() + pad..=r.right() - pad, fy - 23.0);
        let (ver, newer, _) = self.version_of(part);
        let mut bx = r.right() - pad;
            if w::button(ui, &t, Pos2::new(bx, fy), true, Some(w::I_GEAR), "Configurar", Id::unique(("configurar", part.device_id())), Btn::Plain, true) {
                self.open_device(part);
            }
            bx -= w::button_width(&p, Some(w::I_GEAR), "Configurar") + 8.0;
            let vx = r.left() + pad;
            w::text(&p, Pos2::new(vx + 6.0, fy), Align2::CENTER_CENTER, w::I_UPDATE, 11.0, W::Icon, t.t3);
            w::text_fit(&p, Pos2::new(vx + 18.0, fy), Align2::LEFT_CENTER, &ver, (bx - vx - 26.0).max(20.0), 12.0, W::Regular, if newer { t.warn } else { t.t2 });
    }

    // ---------------------------------------------------------- Actualizaciones

    pub(super) fn page_updates(&mut self, ui: &mut egui::Ui, c: Rect) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let pad = t.pad;
        let note_h = 44.0;
        let card = Rect::from_min_max(c.min, Pos2::new(c.right(), c.bottom() - note_h - t.gap));
        w::card(&p, &t, card, 0.0);
        let comps = self.shared.lock().unwrap().updates.clone();
        let x0 = card.left() + pad;
        let x1 = card.right() - pad;
        let cols = [x0, x0 + (x1 - x0) * 0.40, x0 + (x1 - x0) * 0.55, x0 + (x1 - x0) * 0.70];
        let mut y = card.top() + pad;
        for (i, h) in ["COMPONENTE", "INSTALADA", "FECHA", "ESTADO"].iter().enumerate() {
            w::text(&p, Pos2::new(cols[i], y + 16.0), Align2::LEFT_CENTER, h, 11.0, W::Regular, t.t3);
        }
        y += 32.0;
        let Some(comps) = comps else {
            w::text(&p, Pos2::new(x0, y + 30.0), Align2::LEFT_CENTER, "Leyendo versiones…", 13.0, W::Regular, t.t2);
            self.update_note(ui, &t, c, note_h);
            return;
        };
        let row_h = ((card.bottom() - pad - y) / comps.len().max(1) as f32).min(60.0);
        for (i, comp) in comps.iter().enumerate() {
            w::hline(&p, &t, x0..=x1, y);
            let cy = y + row_h / 2.0;
            let ic = Rect::from_center_size(Pos2::new(x0 + 18.0, cy), Vec2::splat(36.0));
            p.rect_filled(ic, 10.0, white(0.06));
            w::text(&p, ic.center(), Align2::CENTER_CENTER, comp.icon, 16.0, W::Icon, t.t1);
            let nw = cols[1] - ic.right() - 24.0;
            w::text_fit(&p, Pos2::new(ic.right() + 12.0, cy - 9.0), Align2::LEFT_CENTER, comp.name, nw, 14.0, W::Semi, t.t1);
            w::text_fit(&p, Pos2::new(ic.right() + 12.0, cy + 10.0), Align2::LEFT_CENTER, &comp.detail, nw, 12.0, W::Regular, t.t2);
            w::text_fit(&p, Pos2::new(cols[1], cy), Align2::LEFT_CENTER, &comp.version, cols[2] - cols[1] - 12.0, 13.0, W::Regular, t.t1);
            let date = comp.date.map_or("—".to_string(), hub_system::updates::date_text);
            w::text_fit(&p, Pos2::new(cols[2], cy), Align2::LEFT_CENTER, &date, cols[3] - cols[2] - 12.0, 13.0, W::Regular, t.t2);
            let (st, tone) = match &comp.check {
                Check::New(v) => (format!("Nueva: {v}"), Tone::Warn),
                Check::Current => ("Al día".to_string(), Tone::Ok),
                Check::Asking => ("Comprobando…".to_string(), Tone::Plain),
                Check::Unknown(why) => (why.to_string(), Tone::Plain),
            };
            w::tag(&p, &t, Pos2::new(cols[3], cy), false, &st, None, tone);
            if w::button(ui, &t, Pos2::new(x1, cy), true, Some(w::I_OPEN), comp.button, Id::unique(("upd", i)), Btn::Plain, true) {
                self.open(comp.target);
            }
            y += row_h;
        }
        self.update_note(ui, &t, c, note_h);
    }

    fn update_note(&self, ui: &egui::Ui, t: &Theme, c: Rect, h: f32) {
        let p = ui.painter();
        let r = Rect::from_min_max(Pos2::new(c.left(), c.bottom() - h), c.max);
        crate::glass::glass(p, t, r, t.r2, 0.0, 1.0);
        w::text(p, Pos2::new(r.left() + 24.0, r.center().y), Align2::CENTER_CENTER, w::I_LOCK, 15.0, W::Icon, t.t1);
        let (asked, busy) = {
            let s = self.shared.lock().unwrap();
            (s.asked, s.updates.iter().flatten().any(|c| c.check == Check::Asking))
        };
        let when = match asked.map(|a| a.elapsed().as_secs() / 60) {
            _ if busy => "Preguntando a cada marca…".to_string(),
            None | Some(0) => "Comprobado ahora mismo.".into(),
            Some(m @ 1..60) => format!("Comprobado hace {m} min."),
            Some(m) => format!("Comprobado hace {} h.", m / 60),
        };
        let bw = w::button_width(p, None, "Buscar") + 24.0;
        w::text_fit(
            p,
            Pos2::new(r.left() + 44.0, r.center().y),
            Align2::LEFT_CENTER,
            &format!("{when} Nexo no instala nada: abre la herramienta oficial de cada marca."),
            r.width() - 56.0 - bw,
            12.0,
            W::Regular,
            t.t2,
        );
        if w::button(ui, t, Pos2::new(r.right() - 6.0, r.center().y), true, None, "Buscar", Id::unique("upd-buscar"), Btn::Plain, !busy) {
            self.check_updates(ui.ctx());
        }
    }

    // ------------------------------------------------------------------ Perfiles

    pub(super) fn page_profiles(&mut self, ui: &mut egui::Ui, c: Rect) {
        let p = ui.painter().clone();
        let t = self.t.clone();
        let pad = t.pad;
        let ch = pad * 2.0 + 112.0 + 16.0 + 40.0;
        let names: Vec<String> = self.store.profiles.iter().map(|p| p.name.clone()).collect();
        let n = names.len() + 1;
        let rows = n.div_ceil(4);
        let total = rows as f32 * ch + (rows.saturating_sub(1)) as f32 * t.gap;
        let off = self.scrolled(ui, c, total);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(c));
        child.set_clip_rect(c.expand2(Vec2::new(30.0, 0.0)));
        for i in 0..n {
            let y = c.top() - off + (i / 4) as f32 * (ch + t.gap);
            let r = cell(&t, c, i % 4, 1, y, ch);
            let resp = child.interact(r, Id::unique(("pcard", i)), Sense::click());
            if i == names.len() {
                // Nuevo perfil.
                w::card(&p, &t, r, if resp.hovered() { 0.8 } else { 0.0 });
                p.rect_stroke(r.shrink(10.0), t.r2, Stroke::new(1.0, white(0.1)), egui::StrokeKind::Inside);
                w::text(&p, r.center() - Vec2::new(0.0, 12.0), Align2::CENTER_CENTER, w::I_ADD, 18.0, W::Icon, t.t1);
                w::text(&p, r.center() + Vec2::new(0.0, 16.0), Align2::CENTER_CENTER, "Nuevo perfil", 13.0, W::Regular, t.t2);
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    let name = app::add_profile(&mut self.store);
                    self.dirty_store();
                    self.modal = Some(Modal::Rename { old: name.clone(), text: name });
                }
                continue;
            }
            let name = &names[i];
            let active = *name == self.store.active;
            w::card(&p, &t, r, if active { 1.0 } else if resp.hovered() { 0.6 } else { 0.0 });
            if active {
                w::selected_ring(&p, &t, r, t.r);
            }
            // Vista previa: manchas difusas con los colores del perfil.
            let pv = Rect::from_min_size(r.min + Vec2::splat(pad), Vec2::new(r.width() - 2.0 * pad, 112.0));
            p.rect_filled(pv, 14.0, Color32::from_rgb(0x0C, 0x0C, 0x11));
            let prof = &self.store.profiles[i];
            let mut cols: Vec<Color32> = vec![];
            let common = prof.lighting.get("*").copied();
            for l in std::iter::once(common).chain(prof.lighting.iter().filter(|(k, _)| k.as_str() != "*").map(|(_, l)| Some(*l))).flatten() {
                if l.effect != Effect::Off && l.brightness > 0 {
                    cols.push(rgb32(l.color).gamma_multiply(0.35 + 0.65 * l.brightness as f32 / 100.0));
                }
                if cols.len() == 3 {
                    break;
                }
            }
            let pv_p = p.with_clip_rect(pv);
            for (j, col) in cols.iter().enumerate() {
                let cx = pv.left() + pv.width() * (0.2 + 0.3 * j as f32);
                let cy = pv.center().y + if j % 2 == 1 { -18.0 } else { 18.0 };
                pv_p.add(egui::epaint::RectShape::filled(Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(70.0)), 35.0, *col).with_blur_width(60.0));
            }
            p.rect_stroke(pv, 14.0, Stroke::new(1.0, white(0.06)), egui::StrokeKind::Inside);
            let ty = pv.bottom() + 16.0;
            let btns_w = if active { 0.0 } else { 64.0 };
            let tw = r.right() - pad - btns_w - (r.left() + pad);
            w::text_fit(&p, Pos2::new(r.left() + pad, ty + 9.0), Align2::LEFT_CENTER, &format!("{:02} · {name}", i + 1), tw - 60.0, 14.0, W::Semi, t.t1);
            w::text_fit(&p, Pos2::new(r.left() + pad, ty + 29.0), Align2::LEFT_CENTER, &light_text(common), tw, 12.0, W::Regular, t.t2);
            let mut clicked_btn = false;
            if active {
                w::tag(&p, &t, Pos2::new(r.right() - pad, ty + 9.0), true, "Activo", None, Tone::Ok);
                if resp.hovered() && w::icon_button(&child, &t, Pos2::new(r.right() - pad - 14.0, ty + 30.0), w::I_EDIT, Id::unique(("ren", i))) {
                    self.modal = Some(Modal::Rename { old: name.clone(), text: name.clone() });
                    clicked_btn = true;
                }
            } else {
                if w::icon_button(&child, &t, Pos2::new(r.right() - pad - 14.0, ty + 18.0), w::I_DELETE, Id::unique(("del", i))) {
                    self.modal = Some(Modal::Delete(name.clone()));
                    clicked_btn = true;
                }
                if w::icon_button(&child, &t, Pos2::new(r.right() - pad - 48.0, ty + 18.0), w::I_EDIT, Id::unique(("ren", i))) {
                    self.modal = Some(Modal::Rename { old: name.clone(), text: name.clone() });
                    clicked_btn = true;
                }
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() && !clicked_btn && !active {
                self.activate_profile(name.clone());
            }
        }
    }

    // ------------------------------------------------------------------- Ajustes

    pub(super) fn page_settings(&mut self, ui: &mut egui::Ui, c: Rect) {
        let t = self.t.clone();
        let pad = t.pad;
        // Nexo.
        let n = startup::APPS.len();
        let start_h = pad * 2.0 + 32.0 + 52.0 + 56.0 * n as f32;
        let off = self.scrolled(ui, c, start_h + t.gap + crate::update::CARD_H);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(c));
        child.set_clip_rect(c.expand2(Vec2::new(30.0, 0.0)));
        let ui = &mut child;
        let p = ui.painter().clone();
        let c = c.translate(Vec2::new(0.0, -off));
        let left = cell(&t, c, 0, 2, c.top(), 0.0);
        let r = Rect::from_min_size(left.min, Vec2::new(left.width(), pad * 2.0 + 32.0 + 3.0 * 60.0));
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_POWER, "Nexo");
        let mut y = r.top() + pad + 32.0;
        let opts = [
            ("Aplicar las luces al encender el PC", "Pone tu perfil en cuanto entras en Windows, sin abrir la ventana", self.cfg.apply_at_login),
            ("Icono junto al reloj", "Al cerrar la ventana, Nexo sigue ahí con tus luces", self.cfg.tray),
            ("Batería junto al reloj", if self.cfg.tray { "Un icono para el ratón y otro para los cascos, con su carga" } else { "Necesita el icono junto al reloj" }, self.cfg.tray && self.cfg.tray_battery),
        ];
        for (i, (title, sub, on)) in opts.iter().enumerate() {
            let rr = Rect::from_min_size(Pos2::new(r.left() + pad, y), Vec2::new(r.width() - 2.0 * pad, 60.0));
            if i > 0 {
                w::hline(&p, &t, rr.left()..=rr.right(), rr.top());
            }
            w::text(&p, Pos2::new(rr.left(), rr.center().y - 9.0), Align2::LEFT_CENTER, title, 13.0, W::Regular, t.t1);
            w::text_fit(&p, Pos2::new(rr.left(), rr.center().y + 10.0), Align2::LEFT_CENTER, sub, rr.width() - 60.0, 12.0, W::Regular, t.t2);
            if w::switch(ui, &t, Pos2::new(rr.right() - 40.0, rr.center().y - 11.0), *on, Id::unique(("nexo-opt", i)), i != 2 || self.cfg.tray) {
                match i {
                    0 => self.cfg.apply_at_login = !on,
                    1 => self.cfg.tray = !on,
                    _ => self.cfg.tray_battery = !on,
                }
                self.save_config();
                if i == 2 && !on {
                    self.ensure_agent();
                    self.share_battery();
                }
            }
            y += 60.0;
        }
        // Aparatos que hay que activar.
        let r2 = Rect::from_min_size(Pos2::new(left.left(), r.bottom() + t.gap), Vec2::new(left.width(), pad * 2.0 + 32.0 + 2.0 * 60.0 + 40.0));
        w::card(&p, &t, r2, 0.0);
        w::card_head(&p, &t, r2.min + Vec2::splat(pad), w::I_BULB, "Luces que activas tú");
        let note = w::text_wrap(
            &p,
            Pos2::new(r2.left() + pad, r2.top() + pad + 30.0),
            "Nexo no les manda nada hasta que las actives: aún no se han probado con tu equipo.",
            r2.width() - 2.0 * pad,
            12.0,
            t.t2,
        );
        let mut y = note.bottom() + 6.0;
        for (i, part) in [Part::Kb, Part::Aio].into_iter().enumerate() {
            let rr = Rect::from_min_size(Pos2::new(r2.left() + pad, y), Vec2::new(r2.width() - 2.0 * pad, 60.0));
            if i > 0 {
                w::hline(&p, &t, rr.left()..=rr.right(), rr.top());
            }
            let inf = info(part);
            w::text(&p, Pos2::new(rr.left() + 14.0, rr.center().y), Align2::CENTER_CENTER, inf.icon, 16.0, W::Icon, t.t2);
            w::text(&p, Pos2::new(rr.left() + 36.0, rr.center().y - 9.0), Align2::LEFT_CENTER, inf.full, 13.0, W::Regular, t.t1);
            let found = self.snap(part.device_id()).is_some();
            let sub = match (found, part) {
                (false, _) => "No detectado",
                (true, Part::Kb) => "Puede borrar los colores por tecla que pusiste con Ozone",
                (true, _) => "Solo luces: la bomba y los ventiladores no se tocan",
            };
            w::text_fit(&p, Pos2::new(rr.left() + 36.0, rr.center().y + 10.0), Align2::LEFT_CENTER, sub, rr.width() - 100.0, 12.0, W::Regular, t.t2);
            let on = self.cfg.enabled.contains(part.device_id());
            if w::switch(ui, &t, Pos2::new(rr.right() - 40.0, rr.center().y - 11.0), on, Id::unique(("optin-set", i)), found || on) {
                if on {
                    self.cfg.enabled.remove(part.device_id());
                    self.save_config();
                } else {
                    self.modal = Some(Modal::Enable(part));
                }
            }
            y += 60.0;
        }

        // Apps de las marcas al iniciar Windows.
        let right = cell(&t, c, 2, 2, c.top(), c.height());
        let (states, busy) = {
            let s = self.shared.lock().unwrap();
            (s.startup.clone(), s.busy)
        };
        let r3 = Rect::from_min_size(right.min, Vec2::new(right.width(), start_h));
        self.update_card(ui, Rect::from_min_size(Pos2::new(right.left(), r3.bottom() + t.gap), Vec2::new(right.width(), crate::update::CARD_H)));
        w::card(&p, &t, r3, 0.0);
        w::card_head(&p, &t, r3.min + Vec2::splat(pad), w::I_ROCKET, "Apps de las marcas al iniciar Windows");
        let removable = self.removable_at_startup();
        let label = if busy { "Esperando permiso…" } else { "Quitar todas del inicio" };
        if w::button(ui, &t, Pos2::new(r3.right() - pad, r3.top() + pad + 12.0), true, None, label, Id::unique("rm-all"), Btn::Strong, !busy && !removable.is_empty()) {
            self.modal = Some(Modal::StartupOff(removable.clone()));
        }
        w::text_wrap(
            &p,
            Pos2::new(r3.left() + pad, r3.top() + pad + 34.0),
            "Nexo arranca con Windows y lleva las luces. Quitar estas apps hace que el PC arranque antes; no se desinstalan y las puedes volver a poner.",
            r3.width() - 2.0 * pad,
            12.0,
            t.t2,
        );
        let mut y = r3.top() + pad + 32.0 + 52.0;
        let Some(states) = states else {
            w::text(&p, Pos2::new(r3.left() + pad, y + 20.0), Align2::LEFT_CENTER, "Mirando qué arranca con Windows…", 13.0, W::Regular, t.t3);
            return;
        };
        let ctx = ui.ctx().clone();
        for (i, (a, st)) in startup::APPS.iter().zip(states.iter()).enumerate() {
            let rr = Rect::from_min_size(Pos2::new(r3.left() + pad, y), Vec2::new(r3.width() - 2.0 * pad, 56.0));
            if i > 0 {
                w::hline(&p, &t, rr.left()..=rr.right(), rr.top());
            }
            let ic = Rect::from_min_size(Pos2::new(rr.left(), rr.center().y - 18.0), Vec2::splat(36.0));
            p.rect_filled(ic, 10.0, white(0.06));
            w::text(&p, ic.center(), Align2::CENTER_CENTER, w::I_ROCKET, 15.0, W::Icon, if st.at_startup { t.t1 } else { t.t3 });
            let tx = ic.right() + 12.0;
            w::text(&p, Pos2::new(tx, rr.center().y - 10.0), Align2::LEFT_CENTER, a.name, 14.0, W::Semi, if st.installed { t.t1 } else { t.t3 });
            let state = match (st.installed, st.at_startup, st.running) {
                (false, ..) => "No está instalada".to_string(),
                (true, true, true) => "Arranca con Windows · abierta ahora".to_string(),
                (true, true, false) => "Arranca con Windows".to_string(),
                (true, false, true) => "No arranca sola · abierta ahora".to_string(),
                (true, false, false) => "No arranca con Windows".to_string(),
            };
            let sub = if a.keep { format!("{state} · {}", a.note) } else { state };
            w::text_fit(&p, Pos2::new(tx, rr.center().y + 10.0), Align2::LEFT_CENTER, &sub, rr.right() - 56.0 - tx, 12.0, W::Regular, if a.keep { t.warn } else { t.t2 });
            if st.installed && w::switch(ui, &t, Pos2::new(rr.right() - 40.0, rr.center().y - 11.0), st.at_startup, Id::unique(("startup", a.id)), !busy) {
                if st.at_startup {
                    self.modal = Some(Modal::StartupOff(vec![a.id]));
                } else {
                    self.set_startup(&ctx, vec![a.id], true);
                }
            }
            y += 56.0;
        }
    }
}

/// Cuántas filas se enseñan y cuántas se resumen en «y N más», si caben `max` renglones.
fn fit_rows(n: usize, max: usize) -> (usize, usize) {
    if n <= max { (n, 0) } else { (max - 1, n + 1 - max) }
}

/// Gráfica de área del último minuto: lo más nuevo a la derecha.
fn graph(p: &egui::Painter, t: &Theme, r: Rect, values: &[f32], max: f32, slots: usize) {
    p.rect_filled(r, 8.0, black(0.18));
    for k in 1..4 {
        let y = r.top() + r.height() * k as f32 / 4.0;
        p.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], Stroke::new(1.0, white(0.04)));
    }
    p.rect_stroke(r, 8.0, Stroke::new(1.0, white(0.06)), egui::StrokeKind::Inside);
    if values.len() < 2 || max <= 0.0 {
        return;
    }
    let step = r.width() / (slots.max(2) - 1) as f32;
    let x0 = r.right() - step * (values.len() - 1) as f32;
    let pts: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| Pos2::new(x0 + step * i as f32, r.bottom() - 1.0 - (r.height() - 4.0) * (v / max).clamp(0.0, 1.0)))
        .collect();
    let top = t.accent.gamma_multiply(0.28);
    let mut m = Mesh::default();
    for pt in &pts {
        m.colored_vertex(*pt, top);
        m.colored_vertex(Pos2::new(pt.x, r.bottom() - 1.0), t.accent.gamma_multiply(0.02));
    }
    for i in 0..(pts.len() - 1) as u32 {
        let a = 2 * i;
        m.add_triangle(a, a + 2, a + 1);
        m.add_triangle(a + 2, a + 3, a + 1);
    }
    p.add(Shape::mesh(m));
    p.add(Shape::line(pts, Stroke::new(1.5, t.accent)));
}

/// Cuadro de saturación y valor, y barra de tono. Devuelve si ha cambiado y si se ha soltado ya.
fn colour_picker(ui: &egui::Ui, sv: Rect, hue: Rect, hsv: &mut [f32; 3], id: &str) -> (bool, bool) {
    let p = ui.painter();
    let [h, s, v] = *hsv;
    let (mut changed, mut done) = (false, false);
    let n = 12usize;
    let mut m = Mesh::default();
    for j in 0..=n {
        for i in 0..=n {
            let (sx, vy) = (i as f32 / n as f32, 1.0 - j as f32 / n as f32);
            m.colored_vertex(Pos2::new(sv.left() + sv.width() * i as f32 / n as f32, sv.top() + sv.height() * j as f32 / n as f32), rgb32(hsv_to_rgb(h, sx, vy)));
        }
    }
    for j in 0..n as u32 {
        for i in 0..n as u32 {
            let a = j * (n as u32 + 1) + i;
            let b = a + n as u32 + 1;
            m.add_triangle(a, a + 1, b);
            m.add_triangle(a + 1, b + 1, b);
        }
    }
    p.add(Shape::mesh(m));
    p.rect_stroke(sv, 2.0, Stroke::new(1.0, white(0.12)), egui::StrokeKind::Inside);
    let resp = ui.interact(sv, Id::unique((id, "sv")), Sense::click_and_drag());
    knob_at(p, Pos2::new(sv.left() + s * sv.width(), sv.top() + (1.0 - v) * sv.height()), rgb32(hsv_to_rgb(h, s, v)));
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            hsv[1] = ((pos.x - sv.left()) / sv.width()).clamp(0.0, 1.0);
            hsv[2] = (1.0 - (pos.y - sv.top()) / sv.height()).clamp(0.0, 1.0);
            changed = true;
        }
    }
    done |= resp.clicked() || resp.drag_stopped();
    // Barra de tono.
    let mut m = Mesh::default();
    let k = 36;
    for i in 0..=k {
        let f = i as f32 / k as f32;
        let c = rgb32(hsv_to_rgb(f, 1.0, 1.0));
        let x = hue.left() + 6.0 + (hue.width() - 12.0) * f;
        m.colored_vertex(Pos2::new(x, hue.top()), c);
        m.colored_vertex(Pos2::new(x, hue.bottom()), c);
    }
    for i in 0..k as u32 {
        let a = 2 * i;
        m.add_triangle(a, a + 2, a + 1);
        m.add_triangle(a + 2, a + 3, a + 1);
    }
    p.circle_filled(Pos2::new(hue.left() + 6.0, hue.center().y), 6.0, rgb32(hsv_to_rgb(0.0, 1.0, 1.0)));
    p.circle_filled(Pos2::new(hue.right() - 6.0, hue.center().y), 6.0, rgb32(hsv_to_rgb(0.0, 1.0, 1.0)));
    p.add(Shape::mesh(m));
    let resp = ui.interact(hue.expand(6.0), Id::unique((id, "hue")), Sense::click_and_drag());
    knob_at(p, Pos2::new(hue.left() + 6.0 + (hue.width() - 12.0) * h, hue.center().y), rgb32(hsv_to_rgb(h, 1.0, 1.0)));
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            hsv[0] = ((pos.x - hue.left() - 6.0) / (hue.width() - 12.0)).clamp(0.0, 0.999);
            if hsv[1] == 0.0 && hsv[2] == 0.0 {
                (hsv[1], hsv[2]) = (1.0, 1.0);
            }
            changed = true;
        }
    }
    done |= resp.clicked() || resp.drag_stopped();
    (changed, done)
}

fn knob_at(p: &egui::Painter, c: Pos2, fill: Color32) {
    p.circle_filled(c + Vec2::new(0.0, 2.0), 10.0, black(0.35));
    p.circle_filled(c, 9.0, fill);
    p.circle_stroke(c, 9.0, Stroke::new(2.0, Color32::WHITE));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comp(name: &'static str, target: Target) -> Component {
        Component { icon: "", name, detail: String::new(), version: "1".into(), date: None, check: Check::Asking, button: "", target }
    }

    #[test]
    fn update_button_goes_to_the_updater() {
        let comps = vec![comp("Gráfica", system::NVIDIA), comp("BIOS de la placa", system::WEB_MSI)];
        assert_eq!(update_for(Part::Board, &comps).map(|c| c.target), Some(system::WEB_MSI));
        assert_eq!(update_for(Part::Gpu, &comps).map(|c| c.target), Some(system::NVIDIA));
        assert!(update_for(Part::Ds4, &comps).is_none(), "el mando no se actualiza");
        assert!(update_for(Part::Kb, &comps).is_none(), "sin fila, sin botón");
    }

    #[test]
    fn app_button_only_when_it_opens_something_else() {
        assert!(show_app_button(system::MSI, Some(system::WEB_MSI)));
        assert!(!show_app_button(system::G_HUB, Some(system::G_HUB)));
        assert!(show_app_button(system::OZONE, None));
    }

    #[test]
    fn only_safe_apps_offer_startup_removal() {
        assert_eq!(startup_id_for("MSI Center"), Some("msi"));
        assert_eq!(startup_id_for("Gigabyte Control Center"), Some("gigabyte"));
        assert_eq!(startup_id_for("Logitech G HUB"), Some("ghub"));
        assert_eq!(startup_id_for("L-Connect 3"), None, "L-Connect regula la bomba");
        assert_eq!(startup_id_for("NVIDIA App"), None);
    }

    #[test]
    fn closing_is_offered_except_for_the_pump_app() {
        assert!(closable("MSI Center"));
        assert!(closable("Gigabyte Control Center"));
        assert!(closable("Logitech G HUB"));
        assert!(!closable("L-Connect 3"), "regula la bomba");
    }

    #[test]
    fn sensors_read_like_spanish() {
        assert_eq!(fmt_sensor(SensorKind::Mhz, Some(3700.0)), "3,7 GHz");
        assert_eq!(fmt_sensor(SensorKind::Mhz, Some(210.0)), "210 MHz");
        assert_eq!(fmt_sensor(SensorKind::MiB, Some(1126.0)), "1,1 GB");
        assert_eq!(fmt_sensor(SensorKind::TempC, None), "—");
    }

    #[test]
    fn pending_list_never_overflows() {
        assert_eq!(fit_rows(0, 3), (0, 0));
        assert_eq!(fit_rows(3, 3), (3, 0));
        assert_eq!(fit_rows(5, 3), (2, 3));
        assert_eq!(fit_rows(2, 1), (0, 2));
    }

    #[test]
    fn light_text_names_effect_and_brightness() {
        let l = Lighting { effect: Effect::Breathing, color: Rgb::new(1, 2, 3), brightness: 60 };
        assert_eq!(light_text(Some(l)), "Respirar · 60%");
        assert_eq!(light_text(Some(Lighting { brightness: 0, ..l })), "Todas las luces apagadas");
    }
}
