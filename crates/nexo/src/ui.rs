//! La ventana de Nexo: barra lateral, cabecera y marco. Cada página está en `pages.rs`.

use crate::{app, pc3d, tower};
use crate::art::{Lit, Part};
use crate::theme::{black, font, hsv_to_rgb, rgb32, rgb_to_hsv, white, Theme, W};
use crate::widgets::{self as w, Btn};
use crate::worker::{Cmd, Msg, Snap};
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Pos2, Rect, ResizeDirection, Sense, Stroke, Vec2, ViewportCommand};
use hub_core::config::{self, AppConfig};
use hub_core::{DeviceId, Effect, Lighting, ProfileStore, SettingValue};
use hub_system::startup::{self, State};
use hub_system::updates::{self, Check, Component};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "effects.rs"]
pub mod effects;
#[path = "pages.rs"]
pub(crate) mod pages;

/// Ancho que ocupan los tres botones de la ventana.
const WINDOW_BUTTONS: f32 = 128.0;
const SEND_EVERY: Duration = Duration::from_millis(50);
const TOAST_SECS: f64 = 6.0;
pub const TITLE: &str = "Nexo";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Lights,
    Devices,
    Updates,
    Profiles,
    Settings,
}

impl Page {
    /// Para la vista previa (`NEXO_VISTA`).
    pub fn named(s: &str) -> Option<Page> {
        Some(match s {
            "inicio" => Page::Home,
            "luces" => Page::Lights,
            "dispositivos" => Page::Devices,
            "actualizaciones" => Page::Updates,
            "perfiles" => Page::Profiles,
            "ajustes" => Page::Settings,
            _ => return None,
        })
    }
    fn title(self) -> (&'static str, &'static str) {
        match self {
            Page::Home => ("Inicio", "Todo tu PC de un vistazo"),
            Page::Lights => ("Iluminación", "Toca un aparato para darle su propio color, o cambia todos a la vez"),
            Page::Devices => ("Dispositivos", "Ajustes e información de cada aparato"),
            Page::Updates => ("Actualizaciones", "Qué versión tienes de cada cosa y dónde actualizarla"),
            Page::Profiles => ("Perfiles", "Combinaciones guardadas de luces y ajustes"),
            Page::Settings => ("Ajustes", "Cómo arranca Nexo y qué más arranca con Windows"),
        }
    }
}

/// Lo que cargan los hilos de fondo.
#[derive(Default)]
pub struct Shared {
    pub updates: Option<Vec<Component>>,
    /// Cuándo se preguntó a las marcas por última vez, y cuántas veces van.
    pub asked: Option<Instant>,
    pub round: u32,
    pub startup: Option<Vec<State>>,
    /// Cambiando el arranque (esperando el permiso de administrador).
    pub busy: bool,
    pub message: Option<String>,
    /// Hay que volver a mandar las luces (se ha cerrado una app que las bloqueaba).
    pub resend: bool,
    /// Módulos de memoria instalados.
    pub ram: Option<Vec<hub_system::memory::Module>>,
}

pub enum Modal {
    /// Galería de efectos de luz.
    Effects,
    /// Qué trae cada versión de Nexo; tras actualizar, solo lo nuevo desde la que se diga.
    Changelog(Option<String>),
    Rename { old: String, text: String },
    Delete(String),
    Enable(Part),
    StartupOff(Vec<&'static str>),
}

pub struct Nexo {
    pub t: Theme,
    pub acrylic: bool,
    pub dry_run: bool,
    pub dir: PathBuf,
    pub store: ProfileStore,
    pub cfg: AppConfig,
    pub tx: Sender<Cmd>,
    rx: Receiver<Msg>,
    pub devices: Vec<Snap>,
    pub detecting: bool,
    pub page: Page,
    /// Pieza elegida en Iluminación; `None` = todas las sincronizadas.
    pub sel: Option<Part>,
    /// Color del editor (h, s, v): se guarda aparte para no perder el tono en el negro.
    pub hsv: [f32; 3],
    pub hex: String,
    pending: Vec<(DeviceId, Lighting)>,
    last_send: Instant,
    dirty: bool,
    toast: Option<(String, f64)>,
    pub modal: Option<Modal>,
    pub shared: Arc<Mutex<Shared>>,
    pub animating: bool,
    /// Alguna pieza se está encendiendo o apagando en el dibujo.
    pub moving: bool,
    pub glow: crate::glow::Glow,
    pub scroll: f32,
    /// Solo en la vista previa: deja la página desplazada aquí.
    pub pin_scroll: Option<f32>,
    /// Se ha movido una barra de la respiración y falta guardarlo.
    pub breath_dirty: bool,
    /// Pulsaciones para seguir el compás del teclado, y el reloj con el que se cuentan.
    pub beat: Option<(Effect, hub_core::beat::Beat)>,
    pub beat_clock: Instant,
    /// «Salir» en el icono: la próxima vez se cierra de verdad.
    /// Turno de cada aparato o salida en los efectos que viajan.
    pub places: std::collections::BTreeMap<String, f32>,
    /// Prueba de conectores en marcha.
    pub wiring: Option<tower::Wiring>,
    pub quitting: Arc<std::sync::atomic::AtomicBool>,
    /// Se ha pulsado un icono junto al reloj: ir a Inicio.
    pub home_asked: Arc<std::sync::atomic::AtomicBool>,
    /// Ventana de Windows, para esconderla.
    pub hwnd: isize,
    /// Arranca escondida (se acaba de actualizar).
    pub hide_at_start: bool,
    pub updater: crate::update::Updater,
    /// Fotogramas pintados.
    pub frames: u64,
    /// Solo en la vista previa: esconder al cerrar aunque sea en seco.
    pub test_hide: bool,
    /// Alto del contenido del editor de luces en el último fotograma.
    pub editor_h: f32,
    /// Las mismas animaciones que se mandan a los aparatos, para pintarlas.
    pub player: hub_core::anim::Player,
    /// Por dónde va la luz en la barra de la gráfica (0–1) y cuándo se calculó.
    pub crossing: Option<(f32, f64)>,
    /// Último minuto de uso, para las gráficas.
    pub hist: crate::history::History,
    /// Fecha de `profiles.toml` la última vez que lo leímos o guardamos.
    store_seen: Option<std::time::SystemTime>,
    /// Fotos reales ya cargadas (None: no hay, se usa el dibujo).
    pub photos: std::collections::HashMap<crate::art::Part, Option<egui::TextureHandle>>,
    pub portraits: std::collections::HashMap<tower::Pic, Option<[egui::TextureHandle; 2]>>,
    pub photos_big: std::collections::HashMap<crate::art::Part, Option<egui::TextureHandle>>,
    /// Hueco del disipador en la foto de la placa, en fracciones de la imagen.
    pub board_hole: Option<[f32; 4]>,
    /// Ajustes recién elegidos que el aparato aún no ha confirmado: (aparato, ajuste) → (valor, cuándo).
    held: std::collections::HashMap<(String, String), (SettingValue, std::time::Instant)>,
    /// Casilla de DPI que se está escribiendo: (aparato:ajuste, texto).
    pub typing: Option<(String, String)>,
    /// Tecla o botón cuyo cambio se está eligiendo.
    pub remap_from: Option<&'static str>,
    /// Elegir pulsando: 0 la tecla que se cambia, 1 la que debe salir, 2 la que se corrige.
    pub capture: Option<usize>,
    pub capture_ready: bool,
    /// Calibrador: posición de luz de la tecla elegida.
    pub calib_key: Option<u8>,
    /// Pintar teclas: elegidas, color del selector y desde dónde se arrastra.
    pub paint_sel: std::collections::BTreeSet<u8>,
    pub paint_hsv: [f32; 3],
    pub paint_hex: String,
    pub paint_drag: Option<(f32, f32)>,
    /// Alto del contenido de la pantalla del aparato en el último fotograma.
    pub keys_h: f32,
    /// Aparato cuya pantalla propia está abierta en «Dispositivos».
    pub device_open: Option<Part>,
    /// Pestaña abierta en esa pantalla.
    pub device_tab: usize,
    /// Última batería que se dejó escrita para los iconos junto al reloj.
    pub shared_battery: Option<(hub_core::battery::Batteries, Instant)>,
    /// Batería de mentira para la vista previa.
    pub pin_battery: Option<f32>,
    pub pin_charging: bool,
    /// Lista de perfiles de la barra lateral abierta.
    pub profiles_open: bool,
    /// Vista previa como si la app oficial de la refrigeración estuviera cerrada.
    pub pin_free: bool,
    /// Solo en la vista previa: temperatura del procesador y modo automático.
    pub pin_temp: Option<f32>,
    /// Solo en la vista previa: modo personalizado, y pieza de Inicio con el ratón encima.
    pub pin_curve: bool,
    pub pin_hover: Option<Part>,
    /// Curva a medio mover, y si se edita la de los ventiladores.
    pub curve_draft: Option<hub_devices::cooling::Curve>,
    pub curve_fan: bool,
    /// Joysticks del mando en directo, y lo que ignora Steam en cada uno (con el mando y la hora en que se miró).
    pub sticks: Arc<Mutex<hub_devices::sticks::Live>>,
    pub steam_zones: Option<(String, Instant, Option<[f32; 2]>)>,
    /// Solo en la vista previa: en qué punto enseñar la prueba de los joysticks.
    pub pin_sticks: Option<String>,
    /// Réplica 3D de la torre y si se está viendo en Iluminación.
    /// Salida elegida de `sel`, si ese aparato tiene varias.
    pub zone: Option<&'static str>,
    pub tower: crate::pc3d::View,
    pub tower_view: bool,
}

impl Nexo {
    pub fn new(
        t: Theme,
        acrylic: bool,
        dry_run: bool,
        dir: PathBuf,
        store: ProfileStore,
        cfg: AppConfig,
        tx: Sender<Cmd>,
        rx: Receiver<Msg>,
        ctx: &egui::Context,
    ) -> Nexo {
        let player = hub_core::anim::Player::new(cfg.tuning());
        let places = tower::places(&cfg);
        let updater = crate::update::Updater::idle(cfg.auto_update);
        let mut n = Nexo {
            crossing: None,
            t,
            acrylic,
            dry_run,
            dir,
            store,
            cfg,
            tx,
            rx,
            devices: vec![],
            detecting: true,
            page: Page::Home,
            sel: None,
            hsv: [0.0, 0.0, 1.0],
            hex: String::new(),
            pending: vec![],
            last_send: Instant::now(),
            dirty: false,
            toast: None,
            modal: None,
            shared: Arc::default(),
            animating: false,
            moving: false,
            glow: Default::default(),
            scroll: 0.0,
            pin_scroll: None,
            breath_dirty: false,
            beat: None,
            beat_clock: Instant::now(),
            places,
            wiring: None,
            sticks: Arc::default(),
            steam_zones: None,
            pin_sticks: None,
            quitting: Arc::default(),
            home_asked: Default::default(),
            hwnd: 0,
            hide_at_start: false,
            updater,
            frames: 0,
            test_hide: false,
            editor_h: 0.0,
            player,
            hist: crate::history::History::new(60),
            store_seen: None,
            photos: Default::default(),
            portraits: Default::default(),
            photos_big: Default::default(),
            board_hole: None,
            held: Default::default(),
            typing: None,
            remap_from: None,
            capture: None,
            capture_ready: false,
            calib_key: None,
            paint_sel: Default::default(),
            paint_hsv: [0.0, 1.0, 1.0],
            paint_hex: "#FF0000".into(),
            paint_drag: None,
            keys_h: 0.0,
            device_open: None,
            device_tab: 0,
            pin_battery: None,
            pin_charging: false,
            profiles_open: false,
            pin_free: false,
            pin_temp: None,
            pin_curve: false,
            pin_hover: None,
            curve_draft: None,
            curve_fan: false,
            zone: None,
            tower: Default::default(),
            tower_view: false,
            shared_battery: None,
        };
        n.store_seen = n.store_mtime();
        n.sync_editor();
        n.load_system(ctx);
        n
    }

    /// Versiones y estado del arranque, en un hilo (leen el registro y `schtasks`).
    pub fn load_system(&self, ctx: &egui::Context) {
        self.check_updates(ctx);
        let (shared, ctx) = (self.shared.clone(), ctx.clone());
        std::thread::spawn(move || {
            let s = startup::states();
            shared.lock().unwrap().startup = Some(s);
            ctx.request_repaint();
            let m = hub_system::memory::modules();
            shared.lock().unwrap().ram = Some(m);
            ctx.request_repaint();
        });
    }

    /// Pregunta a cada marca si hay algo más nuevo. Cada respuesta se enseña en cuanto llega.
    pub fn check_updates(&self, ctx: &egui::Context) {
        let round = {
            let mut s = self.shared.lock().unwrap();
            (s.asked, s.round) = (Some(Instant::now()), s.round + 1);
            s.round
        };
        let (shared, ctx, dry_run) = (self.shared.clone(), ctx.clone(), self.dry_run);
        std::thread::spawn(move || {
            let list = updates::components();
            shared.lock().unwrap().updates = Some(list.clone());
            ctx.request_repaint();
            if cfg!(test) {
                return;
            }
            // Si mientras tanto se ha vuelto a preguntar, esta respuesta ya no vale.
            let tell = move |name: &str, version: Option<String>, check: Check| {
                let mut s = shared.lock().unwrap();
                if s.round != round {
                    return false;
                }
                if let Some(c) = s.updates.iter_mut().flatten().find(|c| c.name == name) {
                    c.check = check;
                    if let Some(v) = version {
                        c.version = v;
                    }
                }
                ctx.request_repaint();
                true
            };
            let logitech = [updates::MOUSE, updates::RECEIVER, updates::HEADSET];
            for c in list.iter().filter(|c| c.check == Check::Asking && !logitech.contains(&c.name)).cloned() {
                let tell = tell.clone();
                std::thread::spawn(move || loop {
                    let check = updates::ask(c.name, &c.version);
                    let known = !matches!(check, Check::Unknown(_));
                    if !tell(c.name, None, check) || known {
                        return;
                    }
                    // Sin internet al arrancar, por ejemplo: se vuelve a intentar.
                    std::thread::sleep(Duration::from_secs(300));
                });
            }
            if !list.iter().any(|c| logitech.contains(&c.name)) {
                return;
            }
            // Los inalámbricos dormidos no contestan: se insiste hasta que se usen.
            let mut missing = logitech.to_vec();
            while !missing.is_empty() {
                let v = firmware(dry_run);
                for (name, found) in logitech.into_iter().zip([v.mouse, v.receiver, v.headset]) {
                    if !missing.contains(&name) {
                        continue;
                    }
                    let check = match &found {
                        Some(v) => updates::ask(name, v),
                        None => Check::Unknown(if name == updates::MOUSE { "Mueve el ratón" } else { "No está encendido" }),
                    };
                    if found.is_some() {
                        missing.retain(|m| *m != name);
                    }
                    if !tell(name, found, check) {
                        return;
                    }
                }
                if !missing.is_empty() {
                    std::thread::sleep(Duration::from_secs(20));
                }
            }
        });
    }

    // ---------------------------------------------------------------- datos

    /// Foto real del aparato, cargada la primera vez que se pide.
    pub fn photo(&mut self, ctx: &egui::Context, part: crate::art::Part) -> Option<egui::TextureHandle> {
        // Hueco de la tarjeta (120 × 84 puntos) en píxeles reales de la pantalla.
        let k = ctx.pixels_per_point();
        let (bw, bh) = ((120.0 * k).round() as u32, (84.0 * k).round() as u32);
        let hole = &mut self.board_hole;
        self.photos
            .entry(part)
            .or_insert_with(|| {
                let (w, h, px) = crate::photos::load(part, bw, bh)?;
                if part == crate::art::Part::Board {
                    *hole = crate::photos::hole(w, h, &px);
                }
                let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
                Some(ctx.load_texture(format!("foto-{part:?}"), img, egui::TextureOptions::LINEAR))
            })
            .clone()
    }

    /// La misma foto en grande para la escena (con niveles reducidos para que no se pixele al encoger).
    pub fn photo_big(&mut self, ctx: &egui::Context, part: crate::art::Part) -> Option<egui::TextureHandle> {
        let hole = &mut self.board_hole;
        self.photos_big
            .entry(part)
            .or_insert_with(|| {
                let (w, h, px) = crate::photos::load(part, 640, 480)?;
                if part == crate::art::Part::Board {
                    *hole = crate::photos::hole(w, h, &px);
                }
                let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
                let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
                Some(ctx.load_texture(format!("foto-grande-{part:?}"), img, opts))
            })
            .clone()
    }

    /// Las dos capas del retrato de una pieza; `None` si se enseña con la foto del aparato.
    pub fn portrait(&mut self, ctx: &egui::Context, pic: tower::Pic) -> Option<[egui::TextureHandle; 2]> {
        self.portraits
            .entry(pic)
            .or_insert_with(|| {
                let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
                crate::photos::layers(pic).map(|l| l.map(|i| ctx.load_texture(format!("retrato-{pic:?}"), i, opts)))
            })
            .clone()
    }

    pub fn snap(&self, id: &str) -> Option<&Snap> {
        self.devices.iter().find(|d| d.id.as_str() == id)
    }

    /// Ids de los aparatos con luces a los que se les puede mandar algo.
    pub fn lit_ids(&self) -> Vec<DeviceId> {
        self.devices
            .iter()
            .filter(|d| !d.effects.is_empty() && config::allowed(&self.cfg.enabled, d.id.as_str()))
            .flat_map(|d| {
                let zones = Part::ALL.into_iter().find(|p| p.device_id() == d.id.as_str()).map(|p| tower::zones(&self.cfg, p)).unwrap_or_default();
                if zones.is_empty() { vec![d.id.clone()] } else { zones.into_iter().map(|z| DeviceId(z.into())).collect() }
            })
            .collect()
    }

    /// Con qué nombre se guarda la luz de un aparato: el suyo o el de su salida principal.
    pub fn light_id(&self, part: Part) -> DeviceId {
        DeviceId(tower::main_zone(&self.cfg, part).unwrap_or(part.device_id()).into())
    }

    /// Lo elegido en Iluminación; `None` si son todos.
    pub fn sel_id(&self) -> Option<DeviceId> {
        let part = self.sel?;
        Some(self.zone.filter(|z| tower::zones(&self.cfg, part).contains(z)).map_or_else(|| self.light_id(part), |z| DeviceId(z.into())))
    }

    /// Elige una pieza, o la suelta si ya lo estaba.
    pub fn pick(&mut self, part: Part, zone: Option<&'static str>) {
        let id = zone.map_or_else(|| self.light_id(part), |z| DeviceId(z.into()));
        (self.sel, self.zone) = if self.sel_id() == Some(id) { (None, None) } else { (Some(part), zone) };
        self.sync_editor();
    }

    /// Nombre de lo elegido.
    pub fn sel_name(&self) -> Option<String> {
        let id = self.sel_id()?;
        tower::slots(&self.cfg).into_iter().find(|s| s.zone == Some(id.as_str())).map(|s| s.name)
    }

    /// Antes de cambiar una sola salida, la luz común de su aparato pasa a cada una de ellas.
    pub fn spread(&mut self) {
        let outs: Vec<DeviceId> = Part::LIT.into_iter().flat_map(|p| tower::zones(&self.cfg, p)).map(|z| DeviceId(z.into())).collect();
        app::spread(&mut self.store, &outs);
    }

    pub fn light_of(&self, sel: Option<Part>) -> Lighting {
        self.light_at(sel.map(|p| self.light_id(p)))
    }

    fn light_at(&self, id: Option<DeviceId>) -> Lighting {
        let key = id.unwrap_or(DeviceId("*".into()));
        self.store.lighting_for(&key).unwrap_or(Lighting { effect: Effect::Static, color: hub_core::Rgb::new(0xFF, 0x6A, 0x1A), brightness: 80 })
    }

    pub fn current(&self) -> Lighting {
        self.light_at(self.sel_id())
    }

    pub fn is_linked(&self, id: &DeviceId) -> bool {
        app::is_linked(&self.store, id)
    }

    /// Recalcula el editor desde la luz guardada.
    pub fn sync_editor(&mut self) {
        let c = self.current().color;
        let (h, s, v) = rgb_to_hsv(c);
        // En grises y negro el tono no existe: se queda el que había.
        let h = if s > 0.0 && v > 0.0 { h } else { self.hsv[0] };
        self.hsv = [h, s, v];
        self.hex = c.to_hex();
        self.t.set_accent(self.light_of(None).color);
    }

    /// Luz que se ve en el dibujo de una pieza: se enciende y se apaga poco a poco.
    pub fn lit_for(&mut self, part: Part, time: f64) -> Lit {
        let key = tower::main_zone(&self.cfg, part).unwrap_or(part.device_id());
        self.lit_key(part, key, key, time)
    }

    /// Luz de una salida; `glow` distingue cada dibujo para encenderlo poco a poco.
    pub fn lit_key(&mut self, part: Part, key: &str, glow: &'static str, time: f64) -> Lit {
        let place = self.places.get(key).or(self.places.get(part.device_id())).copied().unwrap_or_else(|| self.snap(part.device_id()).map_or(0.0, |d| d.place));
        let to = self.lit_now(part, &DeviceId(key.into()), place, time);
        let (lit, moving) = self.glow.step(glow, to, time);
        self.moving |= moving;
        lit
    }

    /// Luz de una pieza de la torre, según la salida que la alimenta.
    pub fn lit_led(&mut self, led: pc3d::Led, time: f64) -> Lit {
        let Some(key) = tower::key_of(&self.cfg, led).map(str::to_string) else {
            // Tiene luz propia, que Nexo no cambia.
            return Lit { color: Some(Color32::WHITE), a: 0.6 };
        };
        let Some(part) = tower::part_of(&key) else { return Lit::OFF };
        self.lit_key(part, &key, led.name(), time)
    }

    /// Luz que le toca ahora mismo a una pieza, con su efecto animado.
    fn lit_now(&mut self, part: Part, id: &DeviceId, place: f32, time: f64) -> Lit {
        let present = self.snap(part.device_id()).is_some_and(|d| !d.effects.is_empty());
        if !present || !config::allowed(&self.cfg.enabled, part.device_id()) {
            return Lit::OFF;
        }
        let Some(l) = self.store.lighting_for(id) else { return Lit::OFF };
        if l.effect == Effect::Off || l.brightness == 0 {
            return Lit::OFF;
        }
        let a = 0.35 + 0.65 * l.brightness as f32 / 100.0;
        self.player.bar = crate::worker::bar_turn(tower::bar(&self.cfg), &self.places, |k| self.store.lighting_for(&DeviceId(k.into())));
        self.player.advance(time);
        if l.effect == Effect::Chase && self.player.bar == Some(place) {
            // Pasada la punta sigue contando como cruzada: si no, al apagarse se vería la barra entera.
            let k = self.player.sweep(&l, place);
            self.animating = true;
            self.crossing = Some((k.unwrap_or(1.5), time));
            return Lit { color: Some(rgb32(l.color)), a: if k.is_some() { a } else { 0.0 } };
        }
        let Some(f) = self.player.frame(&l, place) else { return Lit { color: Some(rgb32(l.color)), a } };
        self.animating = true;
        // El color entero y, aparte, cuánto se enciende: así el dibujo se apaga sin ensuciarse.
        let top = |c: hub_core::Rgb| c.r.max(c.g).max(c.b) as f32;
        let full = if l.effect.native() == Effect::Breathing { top(l.color).max(1.0) } else { 255.0 };
        let k = (top(f.color) / full).min(1.0);
        let color = if l.effect.native() == Effect::Breathing { l.color } else { f.color };
        Lit { color: Some(rgb32(color)), a: a * k }
    }

    /// Vuelve a calcular el turno de cada pieza en los efectos que viajan.
    pub fn send_places(&mut self) {
        self.places = tower::places(&self.cfg);
        let _ = self.tx.send(Cmd::Places(self.places.clone(), tower::bar(&self.cfg)));
    }

    /// Enciende cada salida de un color fijo y apaga lo demás de la torre, para ver qué alimenta cada una.
    pub fn start_wiring(&mut self) {
        self.save_now();
        self.wiring = Some(Default::default());
        let of = |color| Lighting { effect: Effect::Static, color, brightness: 100 };
        let off = Lighting { effect: Effect::Off, ..of(hub_core::Rgb::new(0, 0, 0)) };
        let c = tower::OUTPUTS.each_ref().map(|o| of(o.color));
        let id = |p: Part| DeviceId(p.device_id().into());
        let _ = self.tx.send(Cmd::Test(vec![(id(Part::Board), c[..4].to_vec()), (id(Part::Aio), vec![off, c[4]]), (id(Part::Ram), vec![off]), (id(Part::Gpu), vec![off])]));
    }

    /// Acaba la prueba y devuelve las luces a como estaban; guarda lo contestado si `keep`.
    pub fn end_wiring(&mut self, keep: bool) {
        let Some(w) = self.wiring.take() else { return };
        if keep && w.done() {
            self.cfg.tower = w.map();
            (self.sel, self.zone) = (None, None);
            self.sync_editor();
            if let Err(e) = self.cfg.save(&self.dir) {
                self.say(format!("No se han podido guardar los conectores: {e}"));
            } else {
                self.say("Conectores guardados: los efectos ya siguen el orden real".to_string());
            }
            self.send_places();
        }
        let _ = self.tx.send(Cmd::Test(vec![]));
    }

    /// Cambia la luz de la selección (o la común) y encola el envío.
    pub fn edit(&mut self, l: Lighting) {
        self.spread();
        let all = self.lit_ids();
        let targets = match self.sel_id() {
            None => app::edit_all(&mut self.store, &all, l),
            Some(id) => app::set_lighting(&mut self.store, &all, &id, l),
        };
        for id in targets {
            let l = self.store.lighting_for(&id).unwrap_or(l);
            self.pending.retain(|(p, _)| p != &id);
            self.pending.push((id, l));
        }
        self.dirty = true;
        self.t.set_accent(self.light_of(None).color);
    }

    /// Abre la pantalla propia de un aparato.
    pub fn open_device(&mut self, part: Part) {
        self.go(Page::Devices);
        self.device_open = Some(part);
        self.device_tab = 0;
        self.remap_from = None;
        self.calib_key = None;
        self.scroll = 0.0;
    }

    /// Edita con el color del editor (h, s, v).
    pub fn edit_hsv(&mut self) {
        let [h, s, v] = self.hsv;
        let c = hsv_to_rgb(h, s, v);
        self.hex = c.to_hex();
        let l = self.current();
        let effect = if l.effect == Effect::Off { Effect::Static } else { l.effect };
        let brightness = if l.brightness == 0 { 80 } else { l.brightness };
        self.edit(Lighting { color: c, effect, brightness });
    }

    /// Manda a todos los aparatos la luz guardada (tras vincular, desvincular o cambiar perfil).
    pub fn resend_all(&mut self) {
        for id in self.lit_ids() {
            if let Some(l) = self.store.lighting_for(&id) {
                self.pending.retain(|(p, _)| p != &id);
                self.pending.push((id, l));
            }
        }
        self.dirty = true;
        self.sync_editor();
    }

    pub fn set_setting(&mut self, id: &DeviceId, key: &str, v: SettingValue) {
        let name = self.store.active.clone();
        if let Some(p) = self.store.profiles.iter_mut().find(|p| p.name == name) {
            p.settings.entry(id.0.clone()).or_default().insert(key.to_string(), v.clone());
        }
        if let Some(d) = self.devices.iter_mut().find(|d| &d.id == id) {
            if let Some(s) = d.settings.iter_mut().find(|s| s.key == key) {
                s.value = v.clone();
            }
        }
        self.held.insert((id.0.clone(), key.to_string()), (v.clone(), std::time::Instant::now()));
        let _ = self.tx.send(Cmd::Setting(id.clone(), key.to_string(), v));
        self.dirty = true;
    }

    /// Pinta teclas del teclado (`None`: les quita el color) y las manda todas de una vez.
    pub fn paint_keys(&mut self, leds: &std::collections::BTreeSet<u8>, c: Option<hub_core::Rgb>) {
        let id = DeviceId(Part::Kb.device_id().into());
        let name = self.store.active.clone();
        let Some(p) = self.store.profiles.iter_mut().find(|p| p.name == name) else { return };
        let s = p.settings.entry(id.0.clone()).or_default();
        crate::keymap::paint(s, leds, c);
        let _ = self.tx.send(Cmd::Setting(id, "paint".into(), crate::keymap::order(Some(s))));
        self.dirty = true;
    }

    /// Deja el teclado en color fijo, separado del resto, para que se vea lo pintado.
    pub fn fix_keyboard(&mut self) {
        let id = DeviceId(Part::Kb.device_id().into());
        app::fixed_alone(&mut self.store, &id);
        if let Some(l) = self.store.lighting_for(&id).filter(|_| config::allowed(&self.cfg.enabled, id.as_str())) {
            self.pending.retain(|(p, _)| p != &id);
            self.pending.push((id, l));
        }
        self.dirty = true;
        self.sync_editor();
    }

    pub fn activate_profile(&mut self, name: String) {
        self.store.active = name;
        let _ = self.tx.send(Cmd::Profile(Box::new(self.store.clone())));
        self.pending.clear();
        self.dirty = true;
        self.sync_editor();
    }

    pub fn save_config(&mut self) {
        if let Err(e) = self.cfg.save(&self.dir) {
            self.say(format!("No se han podido guardar los ajustes: {e}"));
        }
        let _ = self.tx.send(Cmd::Enabled(self.cfg.enabled.clone()));
        // En modo de prueba no se toca el arranque de Windows.
        if let Some(agent) = agent_path().filter(|_| !self.dry_run) {
            if let Err(e) = config::sync_autostart(&hub_system::system::HkcuRun, &self.cfg, &agent) {
                self.say(format!("No se ha podido cambiar el arranque: {e}"));
            }
        }
    }

    /// Deja la batería escrita para los iconos junto al reloj: al cambiar y, si no, cada medio minuto.
    fn share_battery(&mut self) {
        if self.dry_run || !self.cfg.tray_battery {
            return;
        }
        let get = |id| self.snap(id).and_then(|s| hub_core::battery::Charge::from_sensors(&s.sensors));
        let now = hub_core::battery::Batteries { mouse: get("logi-mouse"), headset: get("logi-headset") };
        if self.shared_battery.is_none_or(|(b, at)| b != now || at.elapsed() > Duration::from_secs(30)) && now.save(&self.dir).is_ok() {
            self.shared_battery = Some((now, Instant::now()));
        }
    }

    /// El icono junto al reloj atiende las teclas cambiadas y trae de vuelta la ventana: si no está abierto, se abre.
    pub fn ensure_agent(&mut self) {
        if self.dry_run || !self.cfg.tray {
            return;
        }
        if let Some(agent) = agent_path() {
            if let Err(e) = std::process::Command::new(agent).arg("--tray").spawn() {
                self.say(format!("No se ha podido abrir el icono junto al reloj: {e}"));
            }
        }
    }

    fn store_mtime(&self) -> Option<std::time::SystemTime> {
        std::fs::metadata(self.dir.join("profiles.toml")).and_then(|m| m.modified()).ok()
    }

    /// Si el icono del reloj ha cambiado de perfil, lo recoge (sin pisarlo al guardar).
    fn reload_if_changed_outside(&mut self) {
        let now = self.store_mtime();
        if self.dirty || !self.pending.is_empty() || !app::changed_outside(self.store_seen, now) {
            return;
        }
        self.store = ProfileStore::load(&self.dir);
        self.store_seen = now;
        // La animación la lleva el hilo del hardware: sin esto seguiría con el perfil de antes.
        let _ = self.tx.send(Cmd::Profile(Box::new(self.store.clone())));
        self.sync_editor();
    }

    /// Mantiene en pantalla lo que se acaba de elegir hasta que el aparato lo confirme.
    fn apply_held(&mut self) {
        let devices = &mut self.devices;
        self.held.retain(|(id, key), (v, at)| {
            let Some(s) = devices.iter_mut().find(|d| d.id.0 == *id).and_then(|d| d.settings.iter_mut().find(|s| s.key == *key)) else { return false };
            match app::keep_choice(&s.value, v, at.elapsed().as_secs_f32()) {
                Some(show) => {
                    s.value = show;
                    true
                }
                None => false,
            }
        });
    }

    /// Guarda las medidas de esta foto en el historial.
    fn record(&mut self) {
        if !self.hist.due(Instant::now()) {
            return;
        }
        for (key, id, label) in [
            ("cpu", "cpu", "Uso total"),
            ("ram", "cpu", "Memoria usada"),
            ("gpu", "gpu-nvidia-0", "Uso"),
            ("vram", "gpu-nvidia-0", "VRAM usada"),
        ] {
            let v = self.snap(id).and_then(|s| s.sensors.iter().find(|x| x.label == label)).and_then(|x| x.value);
            self.hist.push(key, v);
        }
    }

    pub fn dirty_store(&mut self) {
        self.dirty = true;
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), f64::NAN));
    }

    pub fn open(&mut self, t: hub_system::system::Target) {
        if let Err(e) = hub_system::system::open(t) {
            self.say(format!("No se ha podido abrir: {e}"));
        }
    }

    /// Cierra al momento la app oficial que bloquea un aparato y vuelve a mandar las luces.
    pub fn close_official(&mut self, ctx: &egui::Context, part: Part) {
        let Some(off) = self.snap(part.device_id()).and_then(|s| s.official) else { return };
        let (shared, ctx) = (self.shared.clone(), ctx.clone());
        shared.lock().unwrap().busy = true;
        let agent = agent_path();
        std::thread::spawn(move || {
            let app = pages::startup_id_for(off.name).and_then(startup::app);
            let names = app.map_or(off.process_names, |a| a.processes);
            let mut closed = hub_system::system::close_processes(names) == 0;
            let mut why = "sigue abierta";
            // Lo que corre como administrador (en MSI Center, LEDKeeper2) necesita su permiso.
            if let (false, Some(a), Some(agent)) = (closed, app, agent) {
                match hub_system::system::run_elevated(&agent, &format!("--close {}", a.id)) {
                    Ok(code) => closed = code == 0,
                    Err(_) => why = "sigue abierta: hace falta el permiso de administrador para cerrarla",
                }
            }
            let mut s = shared.lock().unwrap();
            s.busy = false;
            s.resend = true;
            s.message = Some(if closed {
                format!("{} cerrada: Nexo ya controla estas luces", off.name)
            } else {
                format!("{} {why}", off.name)
            });
            ctx.request_repaint();
        });
    }

    /// Quita (o pone) apps de las marcas del arranque. Pide permiso de administrador.
    pub fn set_startup(&mut self, ctx: &egui::Context, ids: Vec<&'static str>, on: bool) {
        let Some(agent) = agent_path() else {
            self.say("Falta nexo-agent.exe junto a Nexo: reinstala Nexo");
            return;
        };
        let (shared, ctx) = (self.shared.clone(), ctx.clone());
        shared.lock().unwrap().busy = true;
        std::thread::spawn(move || {
            let apps: Vec<_> = ids.iter().filter_map(|i| startup::app(i)).collect();
            let mut msg = None;
            for a in &apps {
                if let Err(e) = startup::set_user(a, on) {
                    msg = Some(format!("{}: {e}", a.name));
                }
            }
            let args = format!("--startup {} {}", if on { "on" } else { "off" }, ids.join(","));
            match hub_system::system::run_elevated(&agent, &args) {
                Ok(0) => {}
                Ok(_) => msg = Some("Algo sigue abierto o no se ha podido cambiar (mira agent.log en la carpeta de Nexo)".into()),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => msg = Some("Cancelado: no se ha cambiado nada que necesite permiso".into()),
                Err(e) => msg = Some(format!("No se ha podido pedir permiso: {e}")),
            }
            let states = startup::states();
            let mut s = shared.lock().unwrap();
            s.startup = Some(states);
            s.busy = false;
            s.resend = true;
            s.message = Some(msg.unwrap_or_else(|| {
                if on { "Hecho: volverán a arrancar con Windows".into() } else { "Hecho: ya no arrancan con Windows y están cerradas".into() }
            }));
            ctx.request_repaint();
        });
    }

    /// La X esconde la ventana junto al reloj: las luces animadas y las teclas siguen.
    fn close_or_hide(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        if !ctx.input(|i| i.viewport().close_requested()) || !crate::backdrop::is_visible(self.hwnd) {
            return;
        }
        if app::hides_on_close(self.cfg.tray, self.dry_run && !self.test_hide, self.quitting.load(Ordering::SeqCst)) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.end_wiring(false);
            self.save_now();
            self.ensure_agent();
            crate::backdrop::hide(self.hwnd);
        }
    }

    /// Manda y guarda lo que quede a medias.
    fn save_now(&mut self) {
        if !self.pending.is_empty() {
            let _ = self.tx.send(Cmd::Light(std::mem::take(&mut self.pending)));
        }
        // Solo si hay cambios propios: así no se pisa un perfil elegido desde el reloj.
        if std::mem::take(&mut self.dirty) {
            let _ = self.store.save(&self.dir);
            self.store_seen = self.store_mtime();
        }
    }

    fn flush(&mut self, ctx: &egui::Context) {
        if !self.pending.is_empty() {
            if self.last_send.elapsed() >= SEND_EVERY {
                let _ = self.tx.send(Cmd::Light(std::mem::take(&mut self.pending)));
                self.last_send = Instant::now();
            } else {
                ctx.request_repaint_after(SEND_EVERY);
            }
        }
        if self.dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.dirty = false;
            if let Err(e) = self.store.save(&self.dir) {
                self.say(format!("No se han podido guardar los perfiles: {e}"));
            }
            self.store_seen = self.store_mtime();
        }
    }

    /// Componentes de los que la marca ha publicado algo más nuevo; `None` mientras se leen.
    pub fn pending_updates(&self) -> Option<Vec<hub_system::updates::Component>> {
        let s = self.shared.lock().unwrap();
        s.updates.as_ref().map(|u| u.iter().filter(|c| matches!(c.check, Check::New(_))).cloned().collect())
    }

    pub fn new_updates(&self) -> usize {
        self.pending_updates().map_or(0, |u| u.len())
    }

    /// Apps de marcas que arrancan con Windows y que se pueden quitar sin problema.
    pub fn removable_at_startup(&self) -> Vec<&'static str> {
        let s = self.shared.lock().unwrap();
        let Some(states) = &s.startup else { return vec![] };
        startup::APPS.iter().zip(states).filter(|(a, st)| !a.keep && st.at_startup).map(|(a, _)| a.id).collect()
    }

    // ---------------------------------------------------------------- marco

    fn backdrop(&mut self, p: &egui::Painter, r: Rect, time: f64) {
        if !self.acrylic {
            let mut m = egui::Mesh::default();
            m.colored_vertex(r.left_top(), self.t.solid_top);
            m.colored_vertex(r.right_top(), self.t.solid_top);
            m.colored_vertex(r.right_bottom(), self.t.solid_bottom);
            m.colored_vertex(r.left_bottom(), self.t.solid_bottom);
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(egui::Shape::mesh(m));
        }
        let _ = time;
        p.rect_filled(r, 0.0, self.t.scrim);
    }

    fn titlebar(&mut self, ui: &egui::Ui, r: Rect) {
        let bar = Rect::from_min_max(Pos2::new(r.left() + self.t.sidebar_w + 12.0, r.top()), Pos2::new(r.right() - WINDOW_BUTTONS, r.top() + 44.0));
        let drag = ui.interact(bar, Id::unique("titlebar"), Sense::click_and_drag());
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        if drag.double_clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let p = ui.painter();
        if self.dry_run {
            w::tag(p, &self.t, Pos2::new(r.right() - WINDOW_BUTTONS - 12.0, r.top() + 26.0), true, "Modo de prueba: no se toca el hardware", None, w::Tone::Warn);
        }
        // Redondos y separados del borde, como en la app de música.
        let mut cx = r.right() - 30.0;
        for (what, tip) in [(0, "Cerrar"), (1, if maximized { "Restaurar" } else { "Maximizar" }), (2, "Minimizar")] {
            let br = Rect::from_center_size(Pos2::new(cx, r.top() + 26.0), Vec2::splat(36.0));
            let resp = ui.interact(br, Id::unique(("tb", what)), Sense::click());
            let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
            let d = if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 };
            p.circle_filled(br.center(), 18.0 * (0.86 + 0.14 * h - 0.08 * d), white(0.10 * h + 0.06 * d));
            window_glyph(p, br.center(), what, maximized, white(0.62 + 0.38 * h));
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.on_hover_text(tip).clicked() {
                let cmd = match what {
                    0 => ViewportCommand::Close,
                    1 => ViewportCommand::Maximized(!maximized),
                    _ => ViewportCommand::Minimized(true),
                };
                ui.ctx().send_viewport_cmd(cmd);
            }
            cx -= 40.0;
        }
    }

    /// Bordes para cambiar el tamaño (la ventana no tiene marco de Windows).
    fn resize_edges(&self, ui: &egui::Ui, r: Rect) {
        if ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let e = 5.0;
        let zones = [
            (Rect::from_min_max(r.left_top(), Pos2::new(r.left() + e * 2.0, r.top() + e * 2.0)), ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
            (Rect::from_min_max(Pos2::new(r.right() - e * 2.0, r.bottom() - e * 2.0), r.right_bottom()), ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
            (Rect::from_min_max(Pos2::new(r.right() - e * 2.0, r.top()), Pos2::new(r.right(), r.top() + e * 2.0)), ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
            (Rect::from_min_max(Pos2::new(r.left(), r.bottom() - e * 2.0), Pos2::new(r.left() + e * 2.0, r.bottom())), ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
            (Rect::from_min_max(r.left_top(), Pos2::new(r.left() + e, r.bottom())), ResizeDirection::West, CursorIcon::ResizeWest),
            (Rect::from_min_max(Pos2::new(r.right() - e, r.top()), r.right_bottom()), ResizeDirection::East, CursorIcon::ResizeEast),
            (Rect::from_min_max(r.left_top(), Pos2::new(r.right(), r.top() + e)), ResizeDirection::North, CursorIcon::ResizeNorth),
            (Rect::from_min_max(Pos2::new(r.left(), r.bottom() - e), r.right_bottom()), ResizeDirection::South, CursorIcon::ResizeSouth),
        ];
        for (i, (z, dir, cursor)) in zones.into_iter().enumerate() {
            let resp = ui.interact(z, Id::unique(("resize", i)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
            }
        }
    }

    fn sidebar(&mut self, ui: &egui::Ui, r: Rect) {
        let t = &self.t;
        let side = Rect::from_min_max(Pos2::new(r.left() + 12.0, r.top() + 12.0), Pos2::new(r.left() + t.sidebar_w, r.bottom() - 12.0));
        let p = ui.painter().clone();
        w::card(&p, t, side, 0.0);
        let x0 = side.left() + 12.0;
        let x1 = side.right() - 12.0;
        // Marca: dos anillos blancos que se cruzan.
        let cy = side.top() + 20.0 + 16.0;
        let mark = Pos2::new(x0 + 12.0 + 11.0, cy);
        p.circle_stroke(mark - Vec2::new(3.0, 0.0), 6.5, Stroke::new(2.0, Color32::WHITE));
        p.circle_stroke(mark + Vec2::new(3.0, 0.0), 6.5, Stroke::new(2.0, white(0.55)));
        w::text(&p, Pos2::new(x0 + 12.0 + 32.0, cy), Align2::LEFT_CENTER, TITLE, 16.0, W::Semi, t.t1);

        let badge = self.new_updates();
        let items = [
            (Page::Home, w::I_HOME, "Inicio", 0),
            (Page::Lights, w::I_BULB, "Iluminación", 0),
            (Page::Devices, w::I_DEVICES, "Dispositivos", 0),
            (Page::Updates, w::I_UPDATE, "Actualizaciones", badge),
            (Page::Profiles, w::I_PEOPLE, "Perfiles", 0),
        ];
        let mut y = cy + 16.0 + 24.0;
        for (page, icon, label, count) in items {
            self.nav_item(ui, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(x1 - x0, 40.0)), page, icon, label, count);
            y += 44.0;
        }
        let set = Rect::from_min_size(Pos2::new(x0, side.bottom() - 12.0 - 40.0), Vec2::new(x1 - x0, 40.0));
        self.nav_item(ui, set, Page::Settings, w::I_GEAR, "Ajustes", 0);
        // Perfil: una fila con el que está puesto; al pulsarla, la lista se abre hacia arriba.
        let bar = Rect::from_min_size(Pos2::new(x0, set.top() - 8.0 - 52.0), Vec2::new(x1 - x0, 52.0));
        self.profile_menu(ui, bar, side.top() + 12.0);
    }

    fn profile_menu(&mut self, ui: &egui::Ui, bar: Rect, top: f32) {
        const ROW: f32 = 36.0;
        let t = self.t.clone();
        let p = ui.painter().clone();
        let resp = ui.interact(bar, Id::unique("perfil-barra"), Sense::click());
        w::tile(&p, bar, t.r2);
        if resp.hovered() || self.profiles_open {
            p.rect_filled(bar, t.r2, white(0.05));
        }
        w::text(&p, bar.left_top() + Vec2::new(12.0, 16.0), Align2::LEFT_CENTER, "Perfil", 11.0, W::Regular, t.t3);
        w::text_fit(&p, bar.left_top() + Vec2::new(12.0, 34.0), Align2::LEFT_CENTER, &self.store.active, bar.width() - 48.0, 14.0, W::Semi, t.t1);
        let k = ui.ctx().animate_bool_with_time(Id::unique("perfil-abierto"), self.profiles_open, 0.14);
        // La flecha gira al abrir.
        let (c, h) = (Pos2::new(bar.right() - 20.0, bar.center().y), 2.5 * (1.0 - 2.0 * k));
        p.line(vec![c + Vec2::new(-4.5, h), c - Vec2::new(0.0, h), c + Vec2::new(4.5, h)], Stroke::new(1.5, t.t2));
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.profiles_open = !self.profiles_open;
        }
        if k <= 0.0 {
            return;
        }
        // Si no caben todos, los demás están en la página «Perfiles».
        let max = ((bar.top() - 6.0 - 12.0 - top) / ROW).floor().max(1.0) as usize;
        let all: Vec<String> = self.store.profiles.iter().map(|p| p.name.clone()).collect();
        let names = app::sidebar_profiles(&all, &self.store.active, max);
        let size = Vec2::new(bar.width(), 12.0 + ROW * names.len() as f32);
        let list = Rect::from_min_size(Pos2::new(bar.left(), bar.top() - 6.0 - size.y + 8.0 * (1.0 - k)), size);
        // Pulsar fuera o Escape la cierra.
        let away = ui.input(|i| {
            i.key_pressed(egui::Key::Escape) || (i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|m| !bar.contains(m) && !list.contains(m)))
        });
        if away {
            self.profiles_open = false;
        }
        let mut chosen = None;
        egui::Area::new(Id::unique("perfil-lista")).order(egui::Order::Foreground).fixed_pos(list.min).show(ui.ctx(), |ui| {
            ui.set_opacity(k);
            ui.allocate_rect(list, Sense::click()); // lo de debajo no se pulsa sin querer
            let p = ui.painter().clone();
            p.rect_filled(list, t.r, Color32::from_rgb(38, 40, 49));
            p.rect_stroke(list, t.r, Stroke::new(1.0, white(0.10)), egui::StrokeKind::Inside);
            for (i, name) in names.iter().enumerate() {
                let row = Rect::from_min_size(list.min + Vec2::new(6.0, 6.0 + i as f32 * ROW), Vec2::new(list.width() - 12.0, ROW));
                let resp = ui.interact(row, Id::unique(("perfil-lateral", name)), Sense::click());
                let on = *name == self.store.active;
                if resp.hovered() {
                    p.rect_filled(row, 8.0, white(0.08));
                }
                w::text_fit(&p, Pos2::new(row.left() + 10.0, row.center().y), Align2::LEFT_CENTER, name, row.width() - 40.0, 14.0, if on { W::Semi } else { W::Regular }, t.t1);
                if on {
                    w::text(&p, Pos2::new(row.right() - 14.0, row.center().y), Align2::CENTER_CENTER, w::I_CHECK, 12.0, W::Icon, t.t1);
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && self.profiles_open {
                    chosen = Some(name.clone());
                }
            }
        });
        if let Some(name) = chosen {
            self.profiles_open = false;
            if name != self.store.active {
                self.activate_profile(name);
            }
        }
    }

    fn nav_item(&mut self, ui: &egui::Ui, rect: Rect, page: Page, icon: &str, label: &str, count: usize) {
        let resp = ui.interact(rect, Id::unique(("nav", label)), Sense::click());
        let on = self.page == page;
        let p = ui.painter();
        if on {
            p.rect_filled(rect, self.t.r2, white(0.08));
        } else if resp.hovered() {
            p.rect_filled(rect, self.t.r2, white(0.05));
        }
        let c = if on || resp.hovered() { self.t.t1 } else { self.t.t2 };
        w::text(p, Pos2::new(rect.left() + 22.0, rect.center().y), Align2::CENTER_CENTER, icon, 16.0, W::Icon, c);
        w::text(p, Pos2::new(rect.left() + 44.0, rect.center().y), Align2::LEFT_CENTER, label, 14.0, W::Regular, c);
        if count > 0 {
            let s = count.to_string();
            let bw = (w::text_width(p, &s, 11.0, W::Semi) + 12.0).max(20.0);
            let b = Rect::from_center_size(Pos2::new(rect.right() - 12.0 - bw / 2.0, rect.center().y), Vec2::new(bw, 20.0));
            p.rect_filled(b, 10.0, self.t.warn.gamma_multiply(0.16));
            w::text(p, b.center(), Align2::CENTER_CENTER, s, 11.0, W::Semi, self.t.warn);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.go(page);
        }
    }

    pub fn go(&mut self, page: Page) {
        self.end_wiring(false);
        self.capture = None;
        self.device_open = None;
        if page == Page::Updates || page == Page::Settings {
            if let Ok(mut s) = self.shared.lock() {
                s.message = None;
            }
        }
        if self.page != page {
            self.scroll = 0.0;
        }
        self.page = page;
    }

    fn header(&mut self, ui: &egui::Ui, area: Rect) {
        if self.page == Page::Devices && self.device_open.is_some() {
            // En la pantalla de un aparato el título es el suyo: aquí solo va el botón de volver.
            let t = self.t.clone();
            if w::button(ui, &t, Pos2::new(area.left(), area.top() + 15.0), false, None, "‹  Todos los dispositivos", Id::unique("volver-dispositivos"), w::Btn::Plain, true) {
                self.device_open = None;
                self.capture = None;
                self.scroll = 0.0;
            }
            return;
        }
        let (title, sub) = self.page.title();
        let p = ui.painter();
        w::text(p, Pos2::new(area.left(), area.bottom() - 22.0), Align2::LEFT_BOTTOM, title, 28.0, W::Display, self.t.t1);
        w::text(p, Pos2::new(area.left(), area.bottom()), Align2::LEFT_BOTTOM, sub, 13.0, W::Regular, self.t.t2);
    }

    fn toast(&mut self, ui: &egui::Ui, r: Rect, now: f64) {
        if let Some(m) = self.shared.lock().unwrap().message.take() {
            self.toast = Some((m, now));
        }
        let Some((text, at)) = &mut self.toast else { return };
        if at.is_nan() {
            *at = now;
        }
        let left = TOAST_SECS - (now - *at);
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs_f64(left.min(1.0)));
        let p = ui.painter();
        let tw = w::text_width(p, text, 13.0, W::Regular).min(620.0);
        let cx = r.left() + self.t.sidebar_w + (r.width() - self.t.sidebar_w) / 2.0;
        // Arriba, a la altura del título: abajo taparía las luces.
        let rect = Rect::from_center_size(Pos2::new(cx, r.top() + 84.0), Vec2::new(tw + 40.0, 40.0));
        p.rect_filled(rect, 20.0, Color32::from_rgba_unmultiplied(0x1C, 0x1C, 0x22, 240));
        p.rect_stroke(rect, 20.0, Stroke::new(1.0, white(0.12)), egui::StrokeKind::Inside);
        w::text_fit(p, rect.center(), Align2::CENTER_CENTER, text, 620.0, 13.0, W::Regular, self.t.t1);
        let close = ui.interact(rect, Id::unique("toast"), Sense::click());
        if close.clicked() {
            self.toast = None;
        }
    }

    fn modal(&mut self, ui: &mut egui::Ui, r: Rect) {
        if let Some(Modal::Changelog(since)) = &self.modal {
            let since = since.clone();
            return self.changelog(ui, r, since);
        }
        if matches!(self.modal, Some(Modal::Effects)) {
            return self.fx_gallery(ui, r);
        }
        let Some(m) = &mut self.modal else { return };
        let p = ui.painter().clone();
        // Capa que tapa todo y se come los clics.
        ui.interact(r, Id::unique("modal-bg"), Sense::click_and_drag());
        p.rect_filled(r, 0.0, black(0.55));
        let (title, body, confirm, danger) = match m {
            Modal::Effects | Modal::Changelog(_) => return,
            Modal::Rename { old, .. } => (format!("Cambiar el nombre de «{old}»"), String::new(), "Guardar", false),
            Modal::Delete(n) => (format!("¿Borrar el perfil «{n}»?"), "Se borran sus colores y ajustes guardados. No se puede deshacer.".to_string(), "Borrar", true),
            Modal::Enable(part) => (
                format!("¿Activar las luces de {}?", part_name(*part)),
                match part {
                    Part::Kb => "Es la primera vez que Nexo le manda luces a este teclado. Puede que guarde cada cambio en su memoria y borre los colores por tecla que hayas puesto con la app de Ozone. Mira el teclado al activarlo: si algo va raro, desactívalo aquí mismo.",
                    _ => "Es la primera vez que Nexo le manda luces a la refrigeración. Solo cambia las luces: la velocidad de la bomba y los ventiladores no se toca. Mira el equipo al activarlo.",
                }
                .to_string(),
                "Activar",
                false,
            ),
            Modal::StartupOff(ids) => (
                "¿Quitar estas apps del inicio de Windows?".to_string(),
                format!(
                    "{}. Se cierran ahora y dejan de arrancar con Windows; no se desinstalan y puedes volver a ponerlas aquí. Windows te pedirá permiso de administrador.",
                    ids.iter().filter_map(|i| startup::app(i)).map(|a| a.name).collect::<Vec<_>>().join(", ")
                ),
                "Quitar del inicio",
                false,
            ),
        };
        let cw = 440.0;
        let tmp = p.layout(body.clone(), font(13.0, W::Regular), self.t.t2, cw - 48.0);
        let body_h = if body.is_empty() { 0.0 } else { tmp.size().y + 12.0 };
        let field_h = if matches!(m, Modal::Rename { .. }) { 48.0 } else { 0.0 };
        let ch = 24.0 + 24.0 + 12.0 + body_h + field_h + 16.0 + 30.0 + 24.0;
        let card = Rect::from_center_size(r.center(), Vec2::new(cw, ch));
        w::card(&p, &self.t, card, 0.3);
        p.rect_filled(card, self.t.r, Color32::from_rgba_unmultiplied(0x14, 0x14, 0x19, 200));
        let mut y = card.top() + 24.0;
        w::text(&p, Pos2::new(card.left() + 24.0, y), Align2::LEFT_TOP, &title, 16.0, W::Semi, self.t.t1);
        y += 36.0;
        if !body.is_empty() {
            p.galley(Pos2::new(card.left() + 24.0, y), tmp, self.t.t2);
            y += body_h;
        }
        let mut submit = false;
        if let Modal::Rename { text, .. } = m {
            let field = Rect::from_min_size(Pos2::new(card.left() + 24.0, y), Vec2::new(cw - 48.0, 34.0));
            let resp = ui.put(
                field,
                egui::TextEdit::singleline(text).font(font(14.0, W::Regular)).margin(Vec2::new(10.0, 8.0)).char_limit(32),
            );
            resp.request_focus();
            submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        }
        let by = card.bottom() - 24.0 - 15.0;
        let kind = if danger { Btn::Strong } else { Btn::Strong };
        let ok = w::button(ui, &self.t, Pos2::new(card.right() - 24.0, by), true, None, confirm, Id::unique("modal-ok"), kind, true) || submit;
        let cancel_x = card.right() - 24.0 - w::button_width(&p, None, confirm) - 8.0;
        let cancel = w::button(ui, &self.t, Pos2::new(cancel_x, by), true, None, "Cancelar", Id::unique("modal-cancel"), Btn::Plain, true)
            || ui.input(|i| i.key_pressed(egui::Key::Escape));
        if cancel {
            self.modal = None;
        } else if ok {
            let m = self.modal.take().unwrap();
            match m {
                Modal::Effects | Modal::Changelog(_) => {}
                Modal::Rename { old, text } => {
                    if app::rename_profile(&mut self.store, &old, &text) {
                        self.dirty = true;
                    } else {
                        self.say("Ese nombre está vacío o ya existe");
                    }
                }
                Modal::Delete(n) => {
                    let was_active = self.store.active == n;
                    app::delete_profile(&mut self.store, &n);
                    if was_active {
                        let a = self.store.active.clone();
                        self.activate_profile(a);
                    }
                    self.dirty = true;
                }
                Modal::Enable(part) => {
                    self.cfg.enabled.insert(part.device_id().to_string());
                    self.save_config();
                    self.resend_all();
                }
                Modal::StartupOff(ids) => {
                    let ctx = ui.ctx().clone();
                    self.set_startup(&ctx, ids, false);
                }
            }
        }
    }
}

pub fn part_name(p: Part) -> &'static str {
    match p {
        Part::Gpu => "la gráfica",
        Part::Board => "la placa",
        Part::Aio => "la refrigeración",
        Part::Kb => "el teclado",
        Part::Ds4 => "el mando",
        Part::Mouse => "el ratón",
        Part::Head => "los cascos",
        Part::Ram => "la memoria",
        Part::Strip => "la luz del escritorio",
    }
}

/// En la vista previa, sin tocar nada, valen los de `NEXO_FIRMWARE=ratón,receptor,cascos`.
fn firmware(dry_run: bool) -> hub_devices::logitech::firmware::Versions {
    if !dry_run {
        return hub_devices::logitech::firmware::versions(false);
    }
    let v = std::env::var("NEXO_FIRMWARE").unwrap_or_default();
    let mut it = v.split(',').map(|x| (!x.is_empty()).then(|| x.to_string()));
    let mut next = || it.next().flatten();
    hub_devices::logitech::firmware::Versions { mouse: next(), receiver: next(), headset: next() }
}

/// `nexo-agent.exe` junto a `nexo.exe`, si existe.
pub fn agent_path() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.with_file_name("nexo-agent.exe");
    p.exists().then_some(p)
}

/// Iconos de la ventana (0 cerrar, 1 maximizar o restaurar, 2 minimizar), de trazo fino y esquinas
/// redondas como los de la app de música.
fn window_glyph(p: &egui::Painter, c: Pos2, what: i32, maximized: bool, ink: Color32) {
    let s = Stroke::new(1.1, ink);
    let line = |a: Vec2, b: Vec2| {
        p.line_segment([c + a, c + b], s);
    };
    let square = |min: Vec2, side: f32| {
        p.rect_stroke(Rect::from_min_size(c + min, Vec2::splat(side)), 2.0, s, egui::StrokeKind::Middle);
    };
    match (what, maximized) {
        (0, _) => {
            line(Vec2::new(-4.5, -4.5), Vec2::new(4.5, 4.5));
            line(Vec2::new(-4.5, 4.5), Vec2::new(4.5, -4.5));
        }
        (1, false) => square(Vec2::splat(-4.5), 9.0),
        (1, true) => {
            square(Vec2::new(-4.5, -2.5), 7.0);
            // La hoja de detrás, solo lo que asoma.
            line(Vec2::new(-1.5, -4.5), Vec2::new(2.5, -4.5));
            p.add(egui::epaint::QuadraticBezierShape::from_points_stroke([c + Vec2::new(2.5, -4.5), c + Vec2::new(4.5, -4.5), c + Vec2::new(4.5, -2.5)], false, Color32::TRANSPARENT, s));
            line(Vec2::new(4.5, -2.5), Vec2::new(4.5, 1.5));
        }
        _ => line(Vec2::new(-5.0, 0.0), Vec2::new(5.0, 0.0)),
    }
}

impl eframe::App for Nexo {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// También corre con la ventana escondida.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Devices(d) => {
                    self.devices = d;
                    self.apply_held();
                    self.record();
                    self.share_battery();
                    self.reload_if_changed_outside();
                    self.detecting = false;
                }
                Msg::Error(e) => self.say(e),
            }
        }
        if self.home_asked.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.go(Page::Home);
        }
        if std::mem::take(&mut self.shared.lock().unwrap().resend) {
            self.resend_all();
        }
        if self.hide_at_start && self.frames > 1 && crate::backdrop::is_visible(self.hwnd) {
            self.hide_at_start = false;
            crate::backdrop::hide(self.hwnd);
            crate::backdrop::cloak(self.hwnd, false);
        }
        if !self.dry_run {
            self.update_tick(crate::backdrop::is_visible(self.hwnd), ctx);
        }
        self.close_or_hide(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.animating = false;
        self.moving = false;
        self.frames += 1;
        let r = ui.max_rect();
        let p = ui.painter().clone();
        self.backdrop(&p, r, now);
        self.sidebar(ui, r);
        self.titlebar(ui, r);
        let main = Rect::from_min_max(Pos2::new(r.left() + self.t.sidebar_w + 24.0, r.top() + 56.0), Pos2::new(r.right() - 24.0, r.bottom() - 24.0));
        let head = Rect::from_min_max(main.min, Pos2::new(main.right(), main.top() + 56.0));
        // El título de Ajustes va con su columna, para que empiecen en el mismo sitio.
        let title = if self.page == Page::Settings { head.with_min_x(pages::settings_column(head).0) } else { head };
        self.header(ui, title);
        let content = Rect::from_min_max(Pos2::new(main.left(), head.bottom() + 24.0), main.max);
        match self.page {
            Page::Home => self.page_home(ui, content, now),
            Page::Lights => self.page_lights(ui, content, now),
            Page::Devices => self.page_devices(ui, content, now),
            Page::Updates => self.page_updates(ui, content),
            Page::Profiles => self.page_profiles(ui, content),
            Page::Settings => self.page_settings(ui, content),
        }
        self.toast(ui, r, now);
        self.modal(ui, r);
        self.resize_edges(ui, r);
        self.flush(&ctx);
        if self.moving {
            ctx.request_repaint();
        } else if self.animating {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_now();
        if self.wiring.is_some() {
            // Que no se quede la torre con los colores de la prueba.
            self.end_wiring(false);
            std::thread::sleep(Duration::from_millis(self.cfg.fade_ms as u64 + 400));
        }
        if !self.dry_run && !hub_system::system::updating() {
            hub_devices::govee::switch_off();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::{DeviceStatus, Setting, SettingOptions};

    struct Bench {
        nexo: Nexo,
        ctx: egui::Context,
        time: f64,
        _tx: Sender<Msg>,
        rx: Receiver<Cmd>,
        _dir: tempfile::TempDir,
    }

    impl Bench {
        fn new() -> Bench {
            let dir = tempfile::tempdir().unwrap();
            let ctx = egui::Context::default();
            let t = Theme::dark(hub_core::Rgb::new(255, 255, 255));
            t.apply(&ctx);
            let ((tx, cmds), (msgs, rx)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
            let mut nexo = Nexo::new(t, false, true, dir.path().into(), ProfileStore::default(), AppConfig::default(), tx, rx, &ctx);
            nexo.devices = vec![Snap {
                id: DeviceId(Part::Aio.device_id().into()),
                name: "Refrigeración".into(),
                status: DeviceStatus::Ok,
                sensors: vec![],
                effects: Effect::ALL,
                place: 0.0,
                settings: vec![Setting { key: "cooling".into(), label: String::new(), value: SettingValue::Choice(String::new()), options: SettingOptions::Choices(vec![]) }],
                official: None,
            }];
            Bench { nexo, ctx, time: 0.0, _tx: msgs, rx: cmds, _dir: dir }
        }
        /// Un fotograma; devuelve los textos que se ven.
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<String> {
            self.time += 0.05;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))), time: Some(self.time), events, ..Default::default() };
            let nexo = &mut self.nexo;
            let mut out = self.ctx.clone().run_ui(input, |ui| {
                let r = ui.max_rect();
                let c = Rect::from_min_max(Pos2::new(260.0, 137.0), Pos2::new(1256.0, 776.0));
                match nexo.page {
                    Page::Home => nexo.page_home(ui, c, 0.0),
                    Page::Lights => nexo.page_lights(ui, c, 0.0),
                    Page::Devices => nexo.page_devices(ui, c, 0.0),
                    Page::Settings => nexo.page_settings(ui, c),
                    _ => {}
                }
                nexo.modal(ui, r);
            });
            out.textures_delta.clear();
            out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_string()) } else { None }).collect()
        }
        fn click(&mut self, x: f32, y: f32) {
            let pos = Pos2::new(x, y);
            for _ in 0..6 {
                self.frame(vec![egui::Event::PointerMoved(pos)]);
            }
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
            }
            self.frame(vec![]);
        }
    }

    #[test]
    fn the_chain_of_each_light_joins_it_or_lets_it_go() {
        let mut b = Bench::new();
        b.nexo.go(Page::Lights);
        let gpu = b.nexo.light_id(Part::Gpu);
        let rows = (tower::slots(&b.nexo.cfg).len() + 1).div_ceil(4) as f32;
        let y = if rows > 2.0 { 776.0 - 56.0 * rows - 10.0 * (rows - 1.0) + 28.0 } else { 776.0 - 64.0 * rows - 16.0 * (rows - 1.0) + 32.0 };
        let before = b.nexo.sel;
        b.click(604.0, y);
        assert!(!b.nexo.is_linked(&gpu));
        assert!(b.nexo.sel == before, "solo cambia la cadena");
        b.click(604.0, y);
        assert!(b.nexo.is_linked(&gpu));
    }

    #[test]
    fn home_goes_to_the_settings_or_the_lights_of_that_device() {
        let mut b = Bench::new();
        b.click(340.0, 438.0);
        assert!(b.nexo.page == Page::Devices && b.nexo.device_open == Some(Part::Aio));
        // En el resto del aparato, también a su configuración.
        b.nexo.go(Page::Home);
        b.click(300.0, 470.0);
        assert!(b.nexo.page == Page::Devices && b.nexo.device_open == Some(Part::Aio));
        b.nexo.go(Page::Home);
        b.click(384.0, 438.0);
        assert!(b.nexo.page == Page::Lights && b.nexo.sel == Some(Part::Aio));
        // Los cascos no tienen luces: solo sale Configuración, en el centro.
        b.nexo.go(Page::Home);
        b.click(726.0, 438.0);
        assert!(b.nexo.page == Page::Devices && b.nexo.device_open == Some(Part::Head));
    }

    #[test]
    fn the_name_of_an_icon_shows_only_after_waiting() {
        let mut b = Bench::new();
        let at = || vec![egui::Event::PointerMoved(Pos2::new(384.0, 438.0))];
        let seen = |b: &mut Bench, frames: usize| (0..frames).map(|_| b.frame(at())).last().unwrap().iter().any(|s| s == "Iluminación");
        assert!(!seen(&mut b, 10), "medio segundo: solo el icono");
        assert!(seen(&mut b, 16), "pasado un rato, su nombre");
    }

    #[test]
    fn the_connector_test_lights_each_output_and_remembers_the_answers() {
        let mut b = Bench::new();
        b.nexo.devices.push(Snap { id: DeviceId(Part::Board.device_id().into()), ..b.nexo.devices[0].clone() });
        b.nexo.cfg.enabled.insert(Part::Aio.device_id().into());
        b.nexo.go(Page::Lights);
        b.nexo.tower_view = true;
        b.click(330.0, 538.0);
        assert!(b.nexo.wiring.is_some(), "botón de la prueba");
        let test = b.rx.try_iter().find_map(|c| if let Cmd::Test(l) = c { Some(l) } else { None }).unwrap();
        assert_eq!(test[0].1.iter().map(|l| l.color).collect::<Vec<_>>(), tower::OUTPUTS[..4].iter().map(|o| o.color).collect::<Vec<_>>());
        let texts = b.frame(vec![]);
        assert!(texts.iter().any(|t| t == "Delantero de arriba") && !texts.iter().any(|t| t == "Cambio suave"), "{texts:?}");
        // Sin contestarlo todo no se guarda.
        b.nexo.end_wiring(true);
        assert!(b.nexo.cfg.tower.is_empty());
        assert!(b.rx.try_iter().any(|c| matches!(c, Cmd::Test(l) if l.is_empty())), "las luces vuelven");
        b.nexo.start_wiring();
        b.nexo.wiring.as_mut().unwrap().answers = [Some(1), Some(2), Some(4), Some(5)];
        b.nexo.end_wiring(true);
        assert_eq!(AppConfig::load(&b.nexo.dir).tower["delante-abajo"], "msi-mystic-7c56/jrainbow2");
        // Irse a otra pantalla la termina.
        b.nexo.start_wiring();
        b.nexo.go(Page::Home);
        assert!(b.nexo.wiring.is_none());
    }

    #[test]
    fn the_3d_tower_turns_and_its_pieces_can_be_chosen() {
        let mut b = Bench::new();
        b.nexo.go(Page::Lights);
        b.click(683.0, 170.0);
        assert!(b.nexo.tower_view);
        b.click(577.0, 352.0);
        assert!(b.nexo.sel == Some(Part::Aio) && b.nexo.sel_name().as_deref() == Some("Bomba"), "la bomba");
        assert_eq!(b.nexo.tower.cam, Default::default(), "un clic no la gira");
        let press = |x: f32, pressed| vec![egui::Event::PointerButton { pos: Pos2::new(x, 300.0), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }];
        b.frame(vec![egui::Event::PointerMoved(Pos2::new(400.0, 300.0))]);
        b.frame(press(400.0, true));
        for x in [430.0, 470.0, 520.0] {
            b.frame(vec![egui::Event::PointerMoved(Pos2::new(x, 300.0))]);
        }
        b.frame(press(520.0, false));
        assert!(b.nexo.tower.cam.yaw < crate::pc3d::Camera::default().yaw - 0.3);
        assert!(b.nexo.sel == Some(Part::Aio), "girar no cambia lo elegido");
    }

    #[test]
    fn the_front_fans_the_holder_and_the_board_have_their_own_colour() {
        let mut b = Bench::new();
        b.nexo.devices.push(Snap { id: DeviceId(Part::Board.device_id().into()), ..b.nexo.devices[0].clone() });
        // La placa ya tenía un color propio y las respuestas son las de este PC.
        app::set_linked(&mut b.nexo.store, &DeviceId(Part::Board.device_id().into()), false);
        b.nexo.cfg.tower = tower::Wiring { answers: [Some(2), Some(2), Some(4), Some(1)], focus: None }.map();
        b.nexo.go(Page::Lights);
        let texts = b.frame(vec![]);
        for name in ["Delanteros", "Soporte", "Placa", "Bomba", "Radiador"] {
            assert!(texts.iter().any(|t| t == name), "{name}: {texts:?}");
        }
        let of = |b: &Bench, z: &str| b.nexo.store.lighting_for(&DeviceId(format!("msi-mystic-7c56/{z}"))).unwrap();
        let before = of(&b, "board");
        b.rx.try_iter().count();
        b.nexo.pick(Part::Board, Some("msi-mystic-7c56/jrainbow2"));
        assert_eq!(b.nexo.sel_name().as_deref(), Some("Delanteros"));
        let blue = Lighting { effect: Effect::Static, color: hub_core::Rgb::new(0, 0, 255), brightness: 100 };
        b.nexo.edit(blue);
        assert_eq!((of(&b, "jrainbow2"), of(&b, "jrainbow1"), of(&b, "board")), (blue, before, before));
        assert_eq!(b.nexo.pending, [(DeviceId("msi-mystic-7c56/jrainbow2".into()), blue)], "solo se manda esa");
        // «Placa» son solo sus luces, y volver a tocarla la suelta.
        b.nexo.pick(Part::Board, None);
        assert_eq!(b.nexo.sel_id().unwrap().as_str(), "msi-mystic-7c56/board");
        b.nexo.pick(Part::Board, Some("msi-mystic-7c56/board"));
        assert!(b.nexo.sel.is_none());
    }

    #[test]
    fn an_effect_is_chosen_in_the_gallery_which_stays_open() {
        let mut b = Bench::new();
        b.nexo.go(Page::Lights);
        b.nexo.modal = Some(Modal::Effects);
        b.click(552.0, 461.0);
        assert_eq!(b.nexo.current().effect, Effect::Fire);
        assert!(b.nexo.modal.is_some(), "para seguir probando");
        b.click(40.0, 40.0);
        assert!(b.nexo.modal.is_none(), "pulsar fuera la cierra");
    }

    #[test]
    fn choosing_custom_saves_and_sends_the_curve_before_the_mode() {
        let mut b = Bench::new();
        b.nexo.open_device(Part::Aio);
        b.nexo.pin_scroll = Some(9999.0);
        b.frame(vec![]);
        b.frame(vec![]);
        b.nexo.pin_scroll = None;
        // Las cinco casillas acaban a la misma altura, encima del borde de la tarjeta.
        let y = (100..776).rev().step_by(20).find(|y| {
            b.click(1145.0, *y as f32);
            b.nexo.store.active_profile().unwrap().settings.contains_key(Part::Aio.device_id())
        });
        assert!(y.is_some(), "no se ha encontrado la casilla");
        let sent: Vec<String> = b.rx.try_iter().filter_map(|c| if let Cmd::Setting(_, k, _) = c { Some(k) } else { None }).collect();
        assert_eq!(sent, [hub_devices::lianli::CURVE, hub_devices::lianli::COOLING]);
    }
}
