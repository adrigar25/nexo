//! Versiones nuevas de Nexo: buscarlas y descargarlas en un hilo, y su tarjeta en Ajustes.

use crate::ui::Nexo;
use crate::theme::W;
use crate::widgets::{self as w, Btn};
use eframe::egui::{self, Align2, Id, Pos2, Rect, Vec2};
use hub_system::selfupdate::{self, Manifest, Trouble, Window};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Con la ventana escondida se espera a que nadie esté usando el PC: el cambio apaga Nexo un instante.
const QUIET_SECS: u32 = 60;
/// Alto de cada fila de Ajustes y margen bajo la última.
pub const ROW: f32 = 50.0;
pub const FOOT: f32 = 10.0;
pub const CARD_H: f32 = 20.0 + 32.0 + 2.0 * ROW + FOOT;

#[derive(Debug, Clone, PartialEq, Default)]
pub enum State {
    #[default]
    Unknown,
    Checking,
    Latest,
    /// Hay una nueva y falta que se pida.
    Available(Manifest),
    Downloading(String),
    /// Descargada y comprobada.
    Ready(Manifest),
    Error(Trouble),
}

pub enum Ask {
    Check,
    /// Descargarla y ponerla ya.
    Get,
}

pub struct Updater {
    pub state: Arc<Mutex<State>>,
    pub auto: Arc<AtomicBool>,
    ask: Option<Sender<Ask>>,
    /// Ponerla en cuanto esté descargada.
    now: Arc<AtomicBool>,
    launched: bool,
}

impl Updater {
    /// Sin buscar nada: vista previa y pruebas.
    pub fn idle(auto: bool) -> Updater {
        Updater { state: Default::default(), auto: Arc::new(AtomicBool::new(auto)), ask: None, now: Default::default(), launched: false }
    }

    /// `news` recibe lo que hay que contarle al usuario.
    pub fn start(auto: bool, news: impl Fn(String) + Send + 'static, ctx: egui::Context) -> Updater {
        let (tx, rx) = channel();
        let u = Updater { ask: Some(tx), ..Updater::idle(auto) };
        let (state, auto, now) = (u.state.clone(), u.auto.clone(), u.now.clone());
        std::thread::spawn(move || {
            let Some(dir) = selfupdate::here() else { return };
            // Lo nuevo lo cuenta la ventana de novedades.
            let _ = selfupdate::just_updated(&dir);
            let set = |s: State| {
                *state.lock().unwrap() = s;
                ctx.request_repaint();
            };
            let mut wait = Duration::from_secs(10);
            loop {
                let asked = match rx.recv_timeout(wait) {
                    Ok(a) => Some(a),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                wait = selfupdate::EVERY;
                let get = matches!(asked, Some(Ask::Get));
                set(State::Checking);
                let m = match selfupdate::latest() {
                    Ok(m) if selfupdate::is_newer(selfupdate::VERSION, &m.version) => m,
                    Ok(_) => {
                        set(State::Latest);
                        continue;
                    }
                    Err(e) => {
                        wait = e.wait();
                        set(State::Error(e));
                        continue;
                    }
                };
                if selfupdate::ready(&dir).as_ref() != Some(&m) {
                    // La que ya falló no se repite sola, pero se puede pedir.
                    if !get && (!auto.load(Ordering::SeqCst) || selfupdate::failed(&dir, &m.version)) {
                        set(State::Available(m));
                        continue;
                    }
                    set(State::Downloading(m.version.clone()));
                    if let Err(e) = selfupdate::download(&dir, &m) {
                        wait = e.wait();
                        set(State::Error(e));
                        continue;
                    }
                }
                if get {
                    now.store(true, Ordering::SeqCst);
                } else if auto.load(Ordering::SeqCst) {
                    news(format!("Nexo {} está lista: se pondrá sola cuando cierres la ventana", m.version));
                }
                set(State::Ready(m));
            }
        });
        u
    }

    pub fn ask(&self, a: Ask) {
        if let Some(tx) = &self.ask {
            let _ = tx.send(a);
        }
    }
}

/// Cada cuánto se pregunta a las marcas de los componentes.
const RECHECK: std::time::Duration = std::time::Duration::from_secs(12 * 3600);

/// ¿Toca poner ya la versión lista? `pressed`: lo ha pedido el usuario.
fn due(state: &State, pressed: bool, auto: bool, visible: bool, idle: u32) -> bool {
    matches!(state, State::Ready(_)) && (pressed || (auto && !visible && idle >= QUIET_SECS))
}

/// Lo que se lee en Ajustes y el botón: (estado, botón, si se puede pulsar).
fn words(s: &State) -> (String, &'static str, bool) {
    match s {
        State::Unknown => ("Todavía no se ha buscado".into(), "Buscar", true),
        State::Checking => ("Buscando una versión nueva…".into(), "Buscar", false),
        State::Latest => ("Es la última".into(), "Buscar", true),
        State::Available(m) => (format!("Hay una nueva: {}", m.version), "Actualizar", true),
        State::Downloading(v) => (format!("Descargando la {v}…"), "Actualizar", false),
        // Se dice qué se reinicia: el PC no.
        State::Ready(m) => (format!("La {} está lista: reinicia Nexo para ponerla", m.version), "Reiniciar", true),
        State::Error(e) => (e.to_string(), "Buscar", true),
    }
}

impl Nexo {
    /// En cada vuelta, también con la ventana escondida.
    pub fn update_tick(&mut self, visible: bool, ctx: &egui::Context) {
        // Nexo pasa días abierto: lo de las marcas también se vuelve a mirar.
        if !self.dry_run && self.shared.lock().unwrap().asked.is_some_and(|t| t.elapsed() >= RECHECK) {
            self.check_updates(ctx);
        }
        let state = self.updater.state.lock().unwrap().clone();
        let u = &mut self.updater;
        if u.launched || !due(&state, u.now.load(Ordering::SeqCst), u.auto.load(Ordering::SeqCst), visible, hub_system::system::idle_secs()) {
            return;
        }
        u.launched = true;
        let r = selfupdate::here().ok_or(std::io::ErrorKind::NotFound.into()).and_then(|d| selfupdate::launch(&d, if visible { Window::Open } else { Window::Hidden }));
        if let Err(e) = r {
            self.say(format!("No se ha podido actualizar: {e}"));
        }
    }

    pub fn update_card(&mut self, ui: &egui::Ui, r: Rect) {
        let (p, t) = (ui.painter().clone(), self.t.clone());
        let pad = t.pad;
        w::card(&p, &t, r, 0.0);
        w::card_head(&p, &t, r.min + Vec2::splat(pad), w::I_UPDATE, "Versión de Nexo");
        if w::button(ui, &t, Pos2::new(r.right() - pad, r.top() + pad + 12.0), true, None, "Novedades", Id::unique("version-novedades"), Btn::Plain, true) {
            self.modal = Some(crate::ui::Modal::Changelog(None));
        }
        let row = |i: usize| Rect::from_min_size(Pos2::new(r.left() + pad, r.top() + pad + 32.0 + ROW * i as f32), Vec2::new(r.width() - 2.0 * pad, ROW));
        let line = |rr: Rect, title: &str, sub: &str, room: f32| {
            w::text(&p, Pos2::new(rr.left(), rr.center().y - 9.0), Align2::LEFT_CENTER, title, 13.0, W::Regular, t.t1);
            w::text_fit(&p, Pos2::new(rr.left(), rr.center().y + 10.0), Align2::LEFT_CENTER, sub, rr.width() - room, 12.0, W::Regular, t.t2);
        };
        let auto = self.cfg.auto_update;
        let state = self.updater.state.lock().unwrap().clone();
        let (sub, label, can) = words(&state);
        let a = row(0);
        line(a, &format!("Nexo {}", selfupdate::VERSION), &sub, w::button_width(&p, None, label) + 16.0);
        let kind = if matches!(state, State::Available(_) | State::Ready(_)) { Btn::Strong } else { Btn::Plain };
        if w::button(ui, &t, Pos2::new(a.right(), a.center().y), true, None, label, Id::unique("version-boton"), kind, can && !self.updater.launched) {
            match state {
                State::Ready(_) => self.updater.now.store(true, Ordering::SeqCst),
                State::Available(_) => self.updater.ask(Ask::Get),
                _ => self.updater.ask(Ask::Check),
            }
        }
        let b = row(1);
        w::hline(&p, &t, b.left()..=b.right(), b.top());
        line(b, "Actualizar solo", "Descarga las versiones nuevas y las pone cuando no usas el PC", 60.0);
        if w::switch(ui, &t, Pos2::new(b.right() - 40.0, b.center().y - 11.0), auto, Id::unique("version-sola"), true) {
            self.cfg.auto_update = !auto;
            self.updater.auto.store(!auto, Ordering::SeqCst);
            self.save_config();
            if !auto {
                self.updater.ask(Ask::Check);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_restarts_under_your_nose() {
        let ready = State::Ready(Manifest { version: "9.0.0".into(), notes: vec![], sha256: Default::default() });
        assert!(!due(&ready, false, true, true, 9999), "con la ventana a la vista, solo si se pide");
        assert!(due(&ready, true, false, true, 0));
        assert!(!due(&ready, false, true, false, 5), "alguien está usando el PC");
        assert!(due(&ready, false, true, false, 61));
        assert!(!due(&ready, false, false, false, 9999), "desactivado");
        assert!(!due(&State::Latest, true, true, false, 9999));
        assert_eq!(words(&ready), ("La 9.0.0 está lista: reinicia Nexo para ponerla".into(), "Reiniciar", true));
    }
}
