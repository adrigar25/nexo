#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Nexo: una ventana para las luces, los ajustes, los sensores y las versiones de tu PC.

mod app;
mod changelog;
mod art;
mod pc3d;
mod tower;
mod backdrop;
mod battery;
mod glass;
mod glow;
mod history;
mod keymap;
mod photos;
mod theme;
mod ui;
mod update;
mod widgets;
mod worker;

use eframe::egui;
use hub_core::{AppConfig, ProfileStore};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Icono de la ventana: la marca de Nexo.
fn icon() -> egui::IconData {
    egui::IconData { rgba: hub_system::system::mark_rgba(64), width: 64, height: 64 }
}

fn main() -> eframe::Result {
    let dry_run = std::env::args().any(|a| a == "--dry-run");
    // Vista previa: en seco y con NEXO_VISTA=<página> se abre aparte de la ventana de verdad,
    // directamente en esa página, para poder enseñar un cambio antes de instalarlo.
    let preview = if dry_run { std::env::var("NEXO_VISTA").ok().and_then(|v| ui::Page::named(&v)) } else { None };
    if preview.is_none() && !hub_system::system::claim_single_window(ui::TITLE) {
        return Ok(());
    }
    let dir = hub_devices::transport::data_dir();
    let store = ProfileStore::load(&dir);
    let first_run = !dir.join(hub_core::config::FILE).exists();
    let known = dir.join("ajustes.toml").exists();
    let cfg = AppConfig::load(&dir);
    if !dry_run {
        // La primera vez Nexo pasa a ser la app que arranca con Windows; las demás veces se
        // comprueba que la entrada apunta a este nexo-agent (tras reinstalar o mover la carpeta).
        if first_run {
            let _ = cfg.save(&dir);
        }
        if let Some(agent) = ui::agent_path() {
            let _ = hub_core::config::sync_autostart(&hub_system::system::HkcuRun, &cfg, &agent);
        }
    }
    let accent = store.lighting_for(&hub_core::DeviceId("*".into())).map(|l| l.color).unwrap_or(hub_core::Rgb::new(0xFF, 0x6A, 0x1A));
    let want_acrylic = theme::should_use_acrylic(&backdrop::UserRegistry);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(ui::TITLE)
            .with_icon(icon())
            .with_inner_size(if std::env::var_os("NEXO_PEQUENA").is_some() { [1120.0, 720.0] } else if std::env::var_os("NEXO_ANCHA").is_some() { [2560.0, 1400.0] } else { [1280.0, 800.0] })
            .with_min_inner_size([1120.0, 720.0])
            .with_decorations(false)
            .with_transparent(true),
        ..Default::default()
    };
    eframe::run_native(
        ui::TITLE,
        options,
        Box::new(move |cc| {
            let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(w)) => w.hwnd.get(),
                _ => 0,
            };
            let acrylic = want_acrylic && hwnd != 0 && backdrop::enable_acrylic(windows::Win32::Foundation::HWND(hwnd as *mut _));
            let t = theme::Theme::dark(accent);
            t.apply(&cc.egui_ctx);
            let (tx, rx) = worker::spawn(dry_run, store.clone(), cfg.enabled.clone(), cfg.tuning(), tower::places(&cfg), tower::bar(&cfg), cc.egui_ctx.clone());
            let mut nexo = ui::Nexo::new(t, acrylic, dry_run, dir, store, cfg, tx, rx, &cc.egui_ctx);
            nexo.hwnd = hwnd;
            // Tras actualizarse vuelve como estaba: escondida junto al reloj, sin asomar.
            if !dry_run && std::env::args().any(|a| a == "--escondida") {
                nexo.hide_at_start = nexo.cfg.tray;
                if nexo.hide_at_start {
                    backdrop::cloak(hwnd, true);
                }
            }
            let (quitting, ctx) = (nexo.quitting.clone(), cc.egui_ctx.clone());
            let quit = move || {
                quitting.store(true, std::sync::atomic::Ordering::SeqCst);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
            };
            if !dry_run {
                let (shared, ctx) = (nexo.shared.clone(), cc.egui_ctx.clone());
                nexo.updater = update::Updater::start(nexo.cfg.auto_update, move |m| shared.lock().unwrap().message = Some(m), ctx);
                nexo.modal = changelog::pending(&nexo.dir, known);
                nexo.ensure_agent();
                hub_system::system::on_quit(quit);
                // Las luces del escritorio tienen su propio enchufe: sin avisarlas se quedan encendidas.
                hub_system::system::on_session_end(|| {
                    hub_devices::govee::switch_off();
                });
                let (home, ctx) = (nexo.home_asked.clone(), cc.egui_ctx.clone());
                hub_system::system::on_home(move || {
                    home.store(true, std::sync::atomic::Ordering::SeqCst);
                    ctx.request_repaint();
                });
            } else if let Some(s) = std::env::var("NEXO_ESCONDE").ok().and_then(|v| v.parse().ok()) {
                // Vista previa del cierre junto al reloj: se esconde con la X y sale sola a los `s` segundos.
                nexo.test_hide = true;
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(s));
                    quit();
                });
            }
            if let Some(page) = preview {
                if let Ok(v) = std::env::var("NEXO_NUEVA") {
                    let m = hub_system::selfupdate::Manifest { version: v, notes: vec![], sha256: Default::default() };
                    *nexo.updater.state.lock().unwrap() = update::State::Ready(m);
                }
                nexo.go(page);
                nexo.pin_scroll = std::env::var("NEXO_DESPLAZA").ok().and_then(|v| v.parse().ok());
                nexo.calib_key = std::env::var("NEXO_TECLA").ok().and_then(|v| v.parse().ok());
                nexo.pin_battery = std::env::var("NEXO_BATERIA").ok().and_then(|v| v.parse().ok());
                nexo.pin_charging = std::env::var_os("NEXO_CARGA").is_some();
                nexo.profiles_open = std::env::var_os("NEXO_PERFIL").is_some();
                nexo.pin_free = std::env::var_os("NEXO_LIBRE").is_some();
                nexo.pin_temp = std::env::var("NEXO_TEMP").ok().and_then(|v| v.parse().ok());
                if let Ok(v) = std::env::var("NEXO_3D") {
                    let n: Vec<f32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                    nexo.tower_view = true;
                    nexo.tower.open = std::env::var_os("NEXO_TAPA").is_some();
                    if let [yaw, pitch, zoom] = n[..] {
                        nexo.tower.cam = pc3d::Camera { yaw, pitch, zoom };
                    }
                }
                if let Ok(v) = std::env::var("NEXO_CONECTORES") {
                    let mut w = tower::Wiring::default();
                    for (a, x) in w.answers.iter_mut().zip(v.split(',')) {
                        *a = x.parse().ok();
                    }
                    nexo.wiring = Some(w);
                }
                nexo.pin_sticks = std::env::var("NEXO_JOYSTICKS").ok();
                nexo.pin_curve = std::env::var_os("NEXO_CURVA").is_some();
                nexo.pin_hover = std::env::var("NEXO_RATON").ok().and_then(|v| v.parse::<usize>().ok()).and_then(|i| art::Part::ALL.get(i).copied());
                if let Ok(v) = std::env::var("NEXO_NOVEDADES") {
                    nexo.modal = Some(ui::Modal::Changelog((!v.is_empty()).then_some(v)));
                }
                if std::env::var_os("NEXO_EFECTOS").is_some() {
                    nexo.modal = Some(ui::Modal::Effects);
                }
                nexo.device_tab = std::env::var("NEXO_PESTANA").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
                nexo.remap_from = std::env::var("NEXO_BOTON").ok().and_then(|v| hub_core::remap::by_id(&v)).map(|k| k.id);
                if let Ok(v) = std::env::var("NEXO_PINTA") {
                    nexo.paint_sel = v.split(',').filter_map(|k| k.parse().ok()).collect();
                }
                nexo.sel = std::env::var("NEXO_LUZ").ok().and_then(|v| v.parse::<usize>().ok()).and_then(|i| art::Part::ALL.get(i).copied());
                nexo.zone = std::env::var("NEXO_SALIDA").ok().and_then(|v| tower::output(&v)).map(|o| o.key);
                nexo.device_open = std::env::var("NEXO_APARATO").ok().and_then(|v| v.parse::<usize>().ok()).and_then(|i| art::Part::ALL.get(i).copied());
            }
            Ok(Box::new(nexo))
        }),
    )
}
