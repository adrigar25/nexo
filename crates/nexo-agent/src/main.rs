#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Ayudante de Nexo, sin ventana:
//! - `--apply`: pone las luces del perfil activo al entrar en Windows y termina.
//! - `--tray`: icono junto al reloj para cambiar de perfil o abrir Nexo.
//! - `--startup on|off ids`: quita o pone apps de marcas en el arranque (con permiso de administrador).
//! - `--close ids`: cierra ahora esas apps (con permiso de administrador).
//! - `--install abierta|escondida|cerrada`: pone la versión descargada (se lanza desde `nueva`).
//! - `--version x.y.z`: ¿es esta su versión?
//! `--dry-run` no toca el hardware.

use hub_system::selfupdate::{self, Window};

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    Run { apply: bool, tray: bool, dry_run: bool },
    Startup { on: bool, ids: String },
    /// Cerrar apps de marcas ahora, sin tocar el arranque.
    Close { ids: String },
    Install(Window),
    Version(String),
}

pub fn parse_args(args: &[String]) -> Result<Mode, String> {
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("--install"), w) => return w.and_then(|w| Window::from_arg(w)).map(Mode::Install).ok_or("--install necesita cómo estaba la ventana".into()),
        (Some("--version"), Some(v)) => return Ok(Mode::Version(v.clone())),
        _ => {}
    }
    if args.first().map(String::as_str) == Some("--close") {
        let ids = args.get(1).ok_or("--close necesita las apps")?.clone();
        return Ok(Mode::Close { ids });
    }
    if args.first().map(String::as_str) == Some("--startup") {
        let on = match args.get(1).map(String::as_str) {
            Some("on") => true,
            Some("off") => false,
            _ => return Err("--startup necesita on u off".into()),
        };
        let ids = args.get(2).ok_or("--startup necesita las apps")?.clone();
        return Ok(Mode::Startup { on, ids });
    }
    let (mut apply, mut tray, mut dry_run) = (false, false, false);
    for a in args {
        match a.as_str() {
            "--apply" => apply = true,
            "--tray" => tray = true,
            "--dry-run" => dry_run = true,
            other => return Err(format!("opción desconocida: {other}")),
        }
    }
    if !apply && !tray {
        return Err("usa --apply, --tray o --startup".into());
    }
    Ok(Mode::Run { apply, tray, dry_run })
}

mod battery;
mod cooling;
mod lights;
mod tray;
mod update;

fn log(line: &str) {
    use std::io::Write;
    let dir = hub_devices::transport::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("agent.log")) {
        let _ = writeln!(f, "[{secs}] {line}");
    }
}

/// Aplica el perfil sin solaparse: si ya hay una aplicación en marcha, se repite al acabar.
pub fn apply_serial(dry_run: bool) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static AGAIN: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    loop {
        apply(dry_run);
        if !AGAIN.swap(false, Ordering::SeqCst) {
            break;
        }
    }
    RUNNING.store(false, Ordering::SeqCst);
}

/// Detecta los aparatos y les pone el perfil activo.
pub fn apply(dry_run: bool) {
    let dir = hub_devices::transport::data_dir();
    let mut store = hub_core::ProfileStore::load(&dir);
    if cooling::someone_keeps_it() {
        store = cooling::without_speed(store);
    }
    let cfg = hub_core::AppConfig::load(&dir);
    let _g = hub_devices::lock::hardware();
    let mut devices = hub_devices::registry::detect_all(dry_run);
    log(&format!("perfil «{}» en {} aparatos{}", store.active, devices.len(), if dry_run { " (prueba)" } else { "" }));
    for (id, e) in hub_devices::registry::apply_profile(&mut devices, &store, &cfg.enabled) {
        log(&format!("{}: {e}", id.as_str()));
    }
    // Algunos aparatos juntan escrituras y las mandan al leer sensores.
    std::thread::sleep(std::time::Duration::from_millis(1200));
    for d in devices.iter_mut() {
        let _ = d.sensors();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Err(e) => {
            log(&e);
            std::process::exit(2);
        }
        Ok(Mode::Version(v)) => std::process::exit(if v == selfupdate::VERSION { 0 } else { 1 }),
        Ok(Mode::Install(w)) => std::process::exit(if update::install(w) { 0 } else { 1 }),
        Ok(Mode::Startup { on, ids }) => {
            let Some(apps) = hub_system::startup::parse_ids(&ids) else {
                log(&format!("apps desconocidas: {ids}"));
                std::process::exit(2);
            };
            let mut failed = false;
            for a in apps {
                for e in hub_system::startup::set_machine(a, on) {
                    log(&format!("{}: {e}", a.name));
                    failed = true;
                }
            }
            std::process::exit(if failed { 1 } else { 0 });
        }
        Ok(Mode::Close { ids }) => {
            // L-Connect no se cierra nunca: regula la bomba.
            let Some(apps) = hub_system::startup::parse_ids(&ids).filter(|l| l.iter().all(|a| !a.keep)) else {
                log(&format!("no se puede cerrar: {ids}"));
                std::process::exit(2);
            };
            let mut failed = false;
            for a in apps {
                for p in hub_system::startup::close_now(a) {
                    log(&format!("{}: {p} sigue abierto", a.name));
                    failed = true;
                }
            }
            std::process::exit(if failed { 1 } else { 0 });
        }
        Ok(Mode::Run { apply: do_apply, tray: do_tray, dry_run }) => {
            if do_tray {
                hub_system::system::set_app_id("Nexo.Reloj");
                if do_apply {
                    std::thread::spawn(move || apply_serial(dry_run));
                }
                tray::run(dry_run);
            } else {
                apply(dry_run);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn login_command_applies_then_stays_in_tray() {
        assert_eq!(parse_args(&a("--apply --tray")), Ok(Mode::Run { apply: true, tray: true, dry_run: false }));
        assert_eq!(parse_args(&a("--tray")), Ok(Mode::Run { apply: false, tray: true, dry_run: false }));
        assert_eq!(parse_args(&a("--apply --dry-run")), Ok(Mode::Run { apply: true, tray: false, dry_run: true }));
    }

    #[test]
    fn startup_needs_on_or_off_and_ids() {
        assert_eq!(parse_args(&a("--startup off msi,ghub")), Ok(Mode::Startup { on: false, ids: "msi,ghub".into() }));
        assert_eq!(parse_args(&a("--startup on gigabyte")), Ok(Mode::Startup { on: true, ids: "gigabyte".into() }));
        assert!(parse_args(&a("--startup maybe msi")).is_err());
        assert!(parse_args(&a("--startup off")).is_err());
    }

    #[test]
    fn updating_needs_to_know_how_the_window_was() {
        assert_eq!(parse_args(&a("--install escondida")), Ok(Mode::Install(Window::Hidden)));
        assert!(parse_args(&a("--install")).is_err() && parse_args(&a("--install ya")).is_err());
        assert_eq!(parse_args(&a("--version 1.2.3")), Ok(Mode::Version("1.2.3".into())));
    }

    #[test]
    fn close_needs_ids() {
        assert_eq!(parse_args(&a("--close msi")), Ok(Mode::Close { ids: "msi".into() }));
        assert!(parse_args(&a("--close")).is_err());
    }

    #[test]
    fn nothing_or_unknown_is_an_error() {
        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&a("--borrar")).is_err());
    }
}
