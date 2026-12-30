//! Apps de las marcas que arrancan con Windows: ver si están activas, quitarlas y volver a ponerlas.
//!
//! No desinstala nada. Quitar = servicios en «manual», tareas desactivadas y la marca de
//! «inicio desactivado» que usa el Administrador de tareas. Poner = lo contrario.

use crate::system;
use std::io;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::core::{w, HSTRING};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Services::*;

const NO_WINDOW: u32 = 0x0800_0000;
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

pub struct App {
    pub id: &'static str,
    pub name: &'static str,
    /// Qué se deja de tener al quitarla.
    pub note: &'static str,
    /// Mejor dejarla: no entra en «quitar todas».
    pub keep: bool,
    services: &'static [&'static str],
    tasks: &'static [&'static str],
    /// Principio del nombre de tareas que llevan la fecha y cambian solas.
    dated_tasks: Option<&'static str>,
    /// Valor en `HKCU\...\Run`.
    user_run: Option<&'static str>,
    /// Valor en el `Run` de 32 bits de la máquina.
    machine_run32: Option<&'static str>,
    /// Tarea de inicio de una app de la Store: (paquete, tarea).
    store: Option<(&'static str, &'static str)>,
    pub processes: &'static [&'static str],
}

pub static APPS: &[App] = &[
    App {
        id: "msi",
        name: "MSI Center",
        note: "Nexo pasa a controlar las luces de la placa",
        keep: false,
        services: &["MSI_Center_Service", "Mystic_Light_Service", "MSI_Case_Service", "LightKeeperService"],
        // Arranca LEDKeeper2 al iniciar sesión. Solo la puede leer un administrador.
        tasks: &[r"\MSI Task Host - LEDKeeper2_Host"],
        // Los «avisos» de MSI: cada uno trae su propio MSI.CentralServer.exe y lo abre al iniciar sesión.
        dated_tasks: Some(r"\MSI Task Host - Push"),
        user_run: None,
        machine_run32: None,
        store: Some(("9426MICRO-STARINTERNATION.MSICenter_kzh8wxbdkxb8p", "MSI_Center_UWP")),
        processes: &["LEDKeeper2.exe", "DCv2.exe", "MSI Center.exe", "MSI.CentralServer.exe", "MSI.TerminalServer.exe", "MSI.NotifyServer.exe", "MSI.ToastServer.exe"],
    },
    App {
        id: "gigabyte",
        name: "Gigabyte Control Center",
        note: "Nexo pasa a controlar las luces de la gráfica",
        keep: false,
        services: &["AorusLcdService"],
        tasks: &[r"\GCC"],
        dated_tasks: None,
        user_run: None,
        machine_run32: None,
        store: None,
        processes: &["GCC.exe"],
    },
    App {
        id: "ghub",
        name: "Logitech G HUB",
        note: "Nexo pasa a controlar el ratón. Pierdes tus macros y el ecualizador mientras esté cerrada",
        keep: false,
        services: &["LGHUBUpdaterService"],
        tasks: &[],
        dated_tasks: None,
        user_run: Some("LGHUB"),
        machine_run32: None,
        store: None,
        processes: &["lghub_system_tray.exe", "lghub.exe", "lghub_agent.exe"],
    },
    App {
        id: "ozone",
        name: "Ozone Battle Royale",
        note: "Solo hace falta para cambiar teclas y macros",
        keep: false,
        services: &[],
        tasks: &[],
        dated_tasks: None,
        user_run: None,
        machine_run32: Some("Ozone_BattleRoyale"),
        store: None,
        processes: &["Ozone_BattleRoyale.exe"],
    },
    App {
        id: "lconnect",
        name: "L-Connect 3",
        note: "Mejor déjala: regula la velocidad de la bomba y los ventiladores",
        keep: true,
        services: &["LConnectServiceWatcher", "LConnectService"],
        tasks: &[r"\LianLi\L-Connect 3"],
        dated_tasks: None,
        user_run: None,
        machine_run32: None,
        store: None,
        processes: &["L-Connect 3.exe"],
    },
];

pub fn app(id: &str) -> Option<&'static App> {
    APPS.iter().find(|a| a.id == id)
}

/// Marca de «StartupApproved»: primer byte par = activado, impar = desactivado, ausente = activado.
pub fn approved(bytes: Option<&[u8]>) -> bool {
    bytes.and_then(|b| b.first()).is_none_or(|b| b % 2 == 0)
}

/// ¿Está activada una tarea según su XML? El `<Enabled>` que cuenta es el de `<Settings>`.
pub fn task_enabled(xml: &str) -> bool {
    let settings = xml.split_once("<Settings>").map(|(_, s)| s.split("</Settings>").next().unwrap_or(s)).unwrap_or("");
    !settings.contains("<Enabled>false</Enabled>")
}

/// Lista de identificadores separada por comas; `None` si alguno no es de los nuestros.
/// El ayudante con permisos de administrador solo acepta estos.
pub fn parse_ids(s: &str) -> Option<Vec<&'static App>> {
    if s.trim().is_empty() {
        return None;
    }
    s.split(',').map(|id| app(id.trim())).collect()
}

fn dword(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (mut v, mut len) = (0u32, 4u32);
    unsafe { RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len)) }
        .is_ok()
        .then_some(v)
}

fn binary(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let mut buf = [0u8; 64];
    let mut len = buf.len() as u32;
    unsafe { RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) }
        .is_ok()
        .then(|| buf[..len as usize].to_vec())
}

fn write(root: HKEY, path: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> io::Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), kind.0, Some(data.as_ptr() as *const _), data.len() as u32) }
        .ok()
        .map_err(io::Error::other)
}

fn set_approved(root: HKEY, sub: &str, name: &str, on: bool) -> io::Result<()> {
    let mut b = [0u8; 12];
    b[0] = if on { 2 } else { 3 };
    write(root, &format!(r"{APPROVED}\{sub}"), name, REG_BINARY, &b)
}

fn schtasks(args: &[&str]) -> io::Result<String> {
    let exe = format!(r"{}\System32\schtasks.exe", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
    let o = Command::new(exe).args(args).creation_flags(NO_WINDOW).output()?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(io::Error::other(String::from_utf8_lossy(&o.stderr).trim().to_string()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub installed: bool,
    pub at_startup: bool,
    pub running: bool,
}

/// Estado real de cada app, en el orden de `APPS`. Tarda décimas de segundo: llamar desde un hilo.
pub fn states() -> Vec<State> {
    use sysinfo::{ProcessRefreshKind, RefreshKind, System};
    let sys = System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()));
    let running: Vec<String> = sys.processes().values().map(|p| p.name().to_string_lossy().into_owned()).collect();
    APPS.iter()
        .map(|a| {
            // `Some(activado)` por cada mecanismo que existe en este PC.
            let mut found: Vec<bool> = vec![];
            for s in a.services {
                found.extend(dword(HKEY_LOCAL_MACHINE, &format!(r"SYSTEM\CurrentControlSet\Services\{s}"), "Start").map(|v| v == 2));
            }
            for t in &all_tasks(a) {
                match schtasks(&["/Query", "/TN", t, "/XML"]) {
                    Ok(x) => found.push(task_enabled(&x)),
                    // Existe pero no se deja leer: vale lo que apuntó Nexo al desactivarla.
                    Err(_) if task_exists(t) => found.push(!load_saved().contains_key(&task_key(t))),
                    Err(_) => {}
                }
            }
            if let Some(n) = a.user_run {
                if system::reg_string(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", n).is_some() {
                    found.push(approved(binary(HKEY_CURRENT_USER, &format!(r"{APPROVED}\Run"), n).as_deref()));
                }
            }
            if let Some(n) = a.machine_run32 {
                if system::reg_string(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", n).is_some() {
                    found.push(approved(binary(HKEY_LOCAL_MACHINE, &format!(r"{APPROVED}\Run32"), n).as_deref()));
                }
            }
            if let Some((pkg, task)) = a.store {
                found.extend(dword(HKEY_CURRENT_USER, &format!(r"{PACKAGES}\{pkg}\{task}"), "State").map(|v| v == 2));
            }
            State {
                installed: !found.is_empty(),
                at_startup: found.contains(&true),
                running: a.processes.iter().any(|p| running.iter().any(|r| r.eq_ignore_ascii_case(p))),
            }
        })
        .collect()
}

/// Lo que no necesita administrador (claves de este usuario).
pub fn set_user(a: &App, on: bool) -> io::Result<()> {
    if let Some(n) = a.user_run {
        set_approved(HKEY_CURRENT_USER, "Run", n, on)?;
    }
    if let Some((pkg, task)) = a.store {
        let path = format!(r"{PACKAGES}\{pkg}\{task}");
        if dword(HKEY_CURRENT_USER, &path, "State").is_some() {
            write(HKEY_CURRENT_USER, &path, "State", REG_DWORD, &(if on { 2u32 } else { 1 }).to_le_bytes())?;
        }
    }
    Ok(())
}

/// Lo que necesita administrador. Al quitar, además cierra la app ahora. Devuelve los fallos.
pub fn set_machine(a: &App, on: bool) -> Vec<String> {
    let mut errors = vec![];
    for t in &all_tasks(a) {
        if !task_exists(t) {
            continue;
        }
        match schtasks(&["/Change", "/TN", t, if on { "/ENABLE" } else { "/DISABLE" }]) {
            Ok(_) => {
                let mut saved = load_saved();
                if on {
                    saved.remove(&task_key(t));
                } else {
                    saved.insert(task_key(t), 1);
                }
                store_saved(&saved);
            }
            Err(e) => errors.push(format!("tarea {t}: {e}")),
        }
    }
    if let Some(n) = a.machine_run32 {
        if let Err(e) = set_approved(HKEY_LOCAL_MACHINE, "Run32", n, on) {
            errors.push(format!("{n}: {e}"));
        }
    }
    for s in a.services {
        if let Err(e) = set_service(s, on) {
            errors.push(format!("servicio {s}: {e}"));
        }
    }
    if !on {
        errors.extend(close_now(a).into_iter().map(|p| format!("{p} sigue abierto")));
    }
    errors
}

/// Nuevo valor de `Start` de un servicio, o `None` para no tocarlo. Al quitar solo pasa a manual
/// lo que era automático; al poner, solo restaura lo que Nexo cambió (`saved`).
pub fn service_target(current: u32, on: bool, saved: Option<u32>) -> Option<u32> {
    match (on, current, saved) {
        (false, 2, _) => Some(3),
        (true, 3, Some(s)) => Some(s),
        _ => None,
    }
}

/// Valores originales de `Start` de los servicios que Nexo pasó a manual.
fn saved_path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Nexo").join("servicios.txt"))
}

fn load_saved() -> std::collections::BTreeMap<String, u32> {
    let text = saved_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once('=')).filter_map(|(k, v)| Some((k.trim().to_string(), v.trim().parse().ok()?))).collect()
}

fn store_saved(m: &std::collections::BTreeMap<String, u32>) {
    if let Some(p) = saved_path() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let text: String = m.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        let _ = std::fs::write(p, text);
    }
}

fn service_start(name: &str) -> Option<u32> {
    let mut v = 0u32;
    let mut len = 4u32;
    let path = format!(r"SYSTEM\CurrentControlSet\Services\{name}");
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(path), w!("Start"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len))
    };
    r.is_ok().then_some(v)
}

fn set_service(name: &str, on: bool) -> windows::core::Result<()> {
    let mut saved = load_saved();
    let Some(current) = service_start(name) else { return Ok(()) }; // No está instalado.
    let Some(target) = service_target(current, on, saved.get(name).copied()) else {
        return Ok(());
    };
    if on {
        saved.remove(name);
    } else {
        saved.insert(name.to_string(), current);
    }
    store_saved(&saved);
    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?;
        let r = (|| {
            let s = OpenServiceW(scm, &HSTRING::from(name), SERVICE_CHANGE_CONFIG | SERVICE_STOP | SERVICE_START)?;
            let start = SERVICE_START_TYPE(target);
            let r = ChangeServiceConfigW(s, ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE), start, SERVICE_ERROR(SERVICE_NO_CHANGE), None, None, None, None, None, None, None);
            if r.is_ok() {
                // Arrancarlo o pararlo ya es un extra: puede estar así de antes.
                if on {
                    let _ = StartServiceW(s, None);
                } else {
                    let mut st = SERVICE_STATUS::default();
                    let _ = ControlService(s, SERVICE_CONTROL_STOP, &mut st);
                }
            }
            let _ = CloseServiceHandle(s);
            r
        })();
        let _ = CloseServiceHandle(scm);
        r
    }
}

/// Tareas cuyo nombre empieza por `prefix`, según la lista CSV de `schtasks`.
pub fn tasks_starting(csv: &str, prefix: &str) -> Vec<String> {
    let mut v: Vec<String> = csv.lines().filter_map(|l| l.strip_prefix('"')?.split('"').next()).filter(|n| n.starts_with(prefix)).map(String::from).collect();
    v.sort();
    v.dedup();
    v
}

/// Todas las tareas de una app: las de nombre fijo y las que cambian de nombre en cada versión.
fn all_tasks(a: &App) -> Vec<String> {
    let mut v: Vec<String> = a.tasks.iter().map(|t| t.to_string()).collect();
    if let Some(prefix) = a.dated_tasks {
        v.extend(tasks_starting(&schtasks(&["/Query", "/FO", "CSV", "/NH"]).unwrap_or_default(), prefix));
    }
    v
}

/// Clave con la que se apunta una tarea desactivada por Nexo, junto a los servicios.
fn task_key(task: &str) -> String {
    format!("tarea {}", task.trim_start_matches('\\'))
}

/// ¿Existe la tarea, aunque este usuario no pueda leerla?
fn task_exists(task: &str) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let path = std::path::Path::new(&root).join(r"System32\Tasks").join(task.trim_start_matches('\\'));
    !matches!(std::fs::metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound)
}

fn stop_service(name: &str) {
    unsafe {
        let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else { return };
        if let Ok(s) = OpenServiceW(scm, &HSTRING::from(name), SERVICE_STOP) {
            let mut st = SERVICE_STATUS::default();
            let _ = ControlService(s, SERVICE_CONTROL_STOP, &mut st);
            let _ = CloseServiceHandle(s);
        }
        let _ = CloseServiceHandle(scm);
    }
}

/// Cierra la app entera, con administrador: primero los servicios, que si no vuelven a abrir
/// a los demás. Insiste unos segundos y devuelve lo que siga abierto. No cambia el arranque.
pub fn close_now(a: &App) -> Vec<String> {
    use sysinfo::{ProcessRefreshKind, RefreshKind, System};
    for s in a.services {
        stop_service(s);
    }
    let mut left = vec![];
    let mut clean = 0;
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(700));
        left.clear();
        let sys = System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()));
        for p in sys.processes().values() {
            let name = p.name().to_string_lossy();
            if a.processes.iter().any(|w| w.eq_ignore_ascii_case(&name)) {
                p.kill();
                left.push(name.into_owned());
            }
        }
        // Dos vueltas limpias seguidas: no lo ha reabierto nadie.
        clean = if left.is_empty() { clean + 1 } else { 0 };
        if clean == 2 {
            break;
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_first_byte() {
        assert!(approved(None));
        assert!(approved(Some(&[2, 0])));
        assert!(approved(Some(&[6, 0])));
        assert!(!approved(Some(&[3, 0])));
    }

    #[test]
    fn task_uses_settings_flag_not_trigger() {
        let xml = |trigger: &str, settings: &str| format!("<Task><Triggers><LogonTrigger>{trigger}</LogonTrigger></Triggers><Settings>{settings}</Settings></Task>");
        assert!(task_enabled(&xml("<Enabled>false</Enabled>", "<Enabled>true</Enabled>")));
        assert!(!task_enabled(&xml("<Enabled>true</Enabled>", "<Enabled>false</Enabled>")));
        assert!(task_enabled(&xml("", "")), "sin valor = activada");
    }

    #[test]
    fn finds_the_dated_push_tasks_of_msi() {
        let csv = "\r\n\"\\MSI Task Host - Push20261229152201\",\"N/A\",\"Listo\"\r\n\"\\MSI Task Host - LEDKeeper2_Host\",\"N/A\",\"Listo\"\r\n\"\\Otra\\MSI Task Host - Push1\",\"N/A\",\"Listo\"\r\n\"\\MSI Task Host - Push20261229152201\",\"N/A\",\"Listo\"\r\n";
        assert_eq!(tasks_starting(csv, r"\MSI Task Host - Push"), [r"\MSI Task Host - Push20261229152201"], "solo las suyas y sin repetir");
        assert!(tasks_starting("", r"\MSI").is_empty());
    }

    #[test]
    fn helper_only_accepts_known_ids() {
        assert_eq!(parse_ids("msi,ghub").unwrap().iter().map(|a| a.id).collect::<Vec<_>>(), ["msi", "ghub"]);
        assert!(parse_ids("msi,WinDefend").is_none());
        assert!(parse_ids("").is_none());
    }

    #[test]
    fn services_only_loosen_what_was_automatic_and_restore_it() {
        // 2 = automático, 3 = manual, 4 = desactivado.
        assert_eq!(service_target(2, false, None), Some(3));
        assert_eq!(service_target(4, false, None), None, "desactivado se queda desactivado");
        assert_eq!(service_target(3, false, None), None, "manual se queda manual");
        assert_eq!(service_target(3, true, Some(2)), Some(2), "se restaura lo que tenía");
        assert_eq!(service_target(3, true, None), None, "sin saber lo que tenía, no se toca");
        assert_eq!(service_target(4, true, Some(2)), None, "si lo desactivó otro, no se toca");
    }

    #[test]
    fn msi_includes_the_light_keeper_and_the_task_that_starts_it() {
        let a = app("msi").unwrap();
        for p in ["LEDKeeper2.exe", "DCv2.exe"] {
            assert!(a.processes.contains(&p), "{p} se quedaba abierto");
        }
        assert_eq!(a.tasks, [r"\MSI Task Host - LEDKeeper2_Host"]);
    }

    #[test]
    fn protected_and_missing_tasks_are_told_apart() {
        assert!(!task_exists(r"\Nexo esta tarea no existe"));
        assert_eq!(task_key(r"\GCC"), "tarea GCC");
    }

    #[test]
    fn cooling_app_is_kept() {
        assert!(app("lconnect").unwrap().keep, "regula la bomba");
        assert_eq!(APPS.iter().filter(|a| a.keep).count(), 1);
    }

    #[test]
    #[ignore = "lee este PC"]
    fn real_states() {
        for (a, s) in APPS.iter().zip(states()) {
            println!("{}: {s:?}", a.name);
        }
        for c in crate::updates::components() {
            println!("{} | {} | {} | {:?} | {:?}", c.name, c.detail, c.version, c.date, c.check);
        }
    }
}
