//! Las versiones nuevas de Nexo: se buscan y se ponen aquí cuando la ventana no está en marcha, y
//! aquí se hace siempre el cambio de archivos.

use hub_system::selfupdate::{self, Window};
use hub_system::system;
use std::time::{Duration, Instant};

/// Con la ventana en marcha (abierta o escondida) lo lleva ella.
pub fn watch(dry_run: bool) {
    if dry_run {
        return;
    }
    std::thread::spawn(|| {
        let Some(dir) = selfupdate::here() else { return };
        // Al entrar en Windows hay cosas más urgentes.
        std::thread::sleep(Duration::from_secs(90));
        let _ = selfupdate::just_updated(&dir);
        let mut next = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(30));
            let on = hub_core::AppConfig::load(&hub_devices::transport::data_dir()).auto_update;
            if !on || system::window_running() || Instant::now() < next {
                continue;
            }
            if selfupdate::ready(&dir).is_none() {
                next = Instant::now() + selfupdate::EVERY;
                let r = match selfupdate::latest() {
                    Ok(m) if selfupdate::is_newer(selfupdate::VERSION, &m.version) && !selfupdate::failed(&dir, &m.version) => {
                        selfupdate::download(&dir, &m).inspect_err(|e| crate::log(&format!("actualizar a {}: {e}", m.version)))
                    }
                    r => r.map(|_| ()),
                };
                if let Err(e) = r {
                    next = Instant::now() + e.wait();
                }
            }
            // El cambio apaga Nexo un instante: mejor cuando nadie usa el PC.
            if selfupdate::ready(&dir).is_some() && !system::window_running() && system::idle_secs() >= 60 {
                next = Instant::now() + selfupdate::EVERY;
                if let Err(e) = selfupdate::launch(&dir, Window::Closed) {
                    crate::log(&format!("actualizar: {e}"));
                }
            }
        }
    });
}

/// Cierra el Nexo viejo con calma: la ventana guarda lo suyo y deja la bomba en una velocidad segura.
fn close_old() -> bool {
    system::ask_quit();
    system::close_tray();
    let end = Instant::now() + Duration::from_secs(15);
    while system::window_running() || system::tray_running() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Un instante más para que Windows suelte los archivos.
    std::thread::sleep(Duration::from_millis(400));
    true
}

pub fn install(window: Window) -> bool {
    // Solo tiene sentido desde la carpeta de la descarga.
    let Some(new) = selfupdate::here().filter(|d| d.ends_with("nueva")) else {
        crate::log("--install se lanza desde la descarga");
        return false;
    };
    system::claim_update();
    let tray = system::tray_running();
    let r = selfupdate::install(&new, close_old, |dir| {
        let start = |exe: &str, arg: &str| {
            let mut c = std::process::Command::new(dir.join(exe));
            if !arg.is_empty() {
                c.arg(arg);
            }
            if let Err(e) = c.current_dir(dir).spawn() {
                crate::log(&format!("no se ha podido abrir {exe}: {e}"));
            }
        };
        if tray {
            start("nexo-agent.exe", "--tray");
        }
        match window {
            Window::Open => start("nexo.exe", ""),
            Window::Hidden => start("nexo.exe", "--escondida"),
            Window::Closed => {}
        }
    });
    match &r {
        Ok(()) => crate::log(&format!("Nexo {} puesto", selfupdate::VERSION)),
        Err(e) => crate::log(&format!("Nexo {} no se ha podido poner: {e}", selfupdate::VERSION)),
    }
    r.is_ok()
}
