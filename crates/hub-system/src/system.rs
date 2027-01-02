//! Lo que la ventana le pide a Windows: registro (solo lectura salvo el arranque),
//! fecha, abrir programas y evitar dos ventanas a la vez.

use hub_core::config::RunKey;
use std::io;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

/// Qué abre un botón: una web oficial o un programa instalado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Web(&'static str),
    App(&'static str),
}

pub const G_HUB: Target = Target::App(r"C:\Program Files\LGHUB\system_tray\lghub_system_tray.exe");
pub const L_CONNECT: Target = Target::App(r"C:\Program Files\Lian-Li\L-Connect 3\L-Connect 3.exe");
/// Su propio actualizador pregunta a una dirección que Lian Li ha retirado: la versión nueva solo está en la web.
pub const WEB_LIAN_LI: Target = Target::Web("https://lian-li.com/l-connect3/");
/// Ventana de Steam para añadir un juego que no es suyo.
pub const STEAM_ADD: Target = Target::Web("steam://open/addnonsteamgame");
pub const GIGABYTE: Target = Target::App(r"C:\Program Files\GIGABYTE\Control Center\LaunchGCC.exe");
pub const OZONE: Target = Target::App(r"C:\Program Files\Ozone\BattleRoyale\Ozone_BattleRoyale.exe");
pub const NVIDIA: Target = Target::App(r"C:\Program Files\NVIDIA Corporation\NVIDIA app\CEF\NVIDIA app.exe");
pub const MSI: Target = Target::App(r"shell:AppsFolder\9426MICRO-STARINTERNATION.MSICenter_kzh8wxbdkxb8p!App");
pub const WEB_MSI: Target = Target::Web("https://www.msi.com/Motherboard/MPG-B550-GAMING-PLUS/support");
pub const WINDOWS_UPDATE: Target = Target::Web("ms-settings:windowsupdate-optionalupdates");
pub const WEB_AMD: Target = Target::Web("https://www.amd.com/en/support/download/drivers.html");

pub fn open(t: Target) -> io::Result<()> {
    let path = match t {
        Target::Web(u) => u,
        Target::App(p) => {
            if !p.starts_with("shell:") && !std::path::Path::new(p).exists() {
                return Err(io::Error::new(io::ErrorKind::NotFound, "ese programa no está instalado"));
            }
            p
        }
    };
    open_path(path)
}

pub fn open_path(path: &str) -> io::Result<()> {
    let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(path), None, None, SW_SHOWNORMAL) };
    // ShellExecuteW devuelve más de 32 si va bien.
    if r.0 as isize > 32 { Ok(()) } else { Err(io::Error::other("Windows no ha podido abrirlo")) }
}

pub fn today() -> Date {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    Date { y: t.wYear as i32, m: t.wMonth as u32, d: t.wDay as u32 }
}

pub struct Driver {
    pub name: String,
    pub provider: String,
    pub version: String,
    pub date: String,
}

pub struct Program {
    pub name: String,
    pub version: String,
}

pub fn reg_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    let mut buf = [0u16; 512];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, &path, &name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
    r.is_ok().then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
}

fn subkeys(path: &str) -> Vec<String> {
    subkeys_of(HKEY_LOCAL_MACHINE, path)
}

fn subkeys_of(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    let mut key = HKEY::default();
    unsafe {
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut key).is_err() {
            return out;
        }
        for i in 0.. {
            let mut buf = [0u16; 260];
            let mut len = buf.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let _ = RegCloseKey(key);
    }
    out
}

/// Controladores de pantalla, sistema y sonido.
pub fn drivers() -> Vec<Driver> {
    let mut out = vec![];
    for class in ["{4d36e968-e325-11ce-bfc1-08002be10318}", "{4d36e97d-e325-11ce-bfc1-08002be10318}", "{4d36e96c-e325-11ce-bfc1-08002be10318}"] {
        let base = format!(r"SYSTEM\CurrentControlSet\Control\Class\{class}");
        for k in subkeys(&base) {
            let p = format!(r"{base}\{k}");
            let get = |n| reg_string(HKEY_LOCAL_MACHINE, &p, n).unwrap_or_default();
            let d = Driver { name: get("DriverDesc"), provider: get("ProviderName"), version: get("DriverVersion"), date: get("DriverDate") };
            if !d.name.is_empty() {
                out.push(d);
            }
        }
    }
    out
}

pub fn programs() -> Vec<Program> {
    let mut out = vec![];
    for base in [r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"] {
        for k in subkeys(base) {
            let p = format!(r"{base}\{k}");
            if let Some(name) = reg_string(HKEY_LOCAL_MACHINE, &p, "DisplayName") {
                out.push(Program { name, version: reg_string(HKEY_LOCAL_MACHINE, &p, "DisplayVersion").unwrap_or_default() });
            }
        }
    }
    out
}

/// `(versión, fecha)` de la BIOS.
pub fn bios() -> Option<(String, String)> {
    const P: &str = r"HARDWARE\DESCRIPTION\System\BIOS";
    Some((reg_string(HKEY_LOCAL_MACHINE, P, "BIOSVersion")?, reg_string(HKEY_LOCAL_MACHINE, P, "BIOSReleaseDate").unwrap_or_default()))
}

/// `MPG B550 GAMING PLUS (MS-7C56)`.
pub fn board() -> Option<String> {
    reg_string(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS", "BaseBoardProduct")
}

/// `HKCU\...\Run`: programas que arrancan con la sesión de este usuario.
pub struct HkcuRun;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

impl RunKey for HkcuRun {
    fn set(&self, name: &str, cmd: &str) -> io::Result<()> {
        let data: Vec<u16> = cmd.encode_utf16().chain([0]).collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), &HSTRING::from(name), REG_SZ.0, Some(data.as_ptr() as *const _), (data.len() * 2) as u32) }
            .ok()
            .map_err(io::Error::other)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), &HSTRING::from(name)) };
        if r == ERROR_FILE_NOT_FOUND { Ok(()) } else { r.ok().map_err(io::Error::other) }
    }
}

const WINDOW_MUTEX: &str = "Local\\NexoVentana";

/// `false` si ya hay una ventana abierta (y la trae al frente).
pub fn claim_single_window(title: &str) -> bool {
    unsafe {
        let m = windows::Win32::System::Threading::CreateMutexW(None, false, &HSTRING::from(WINDOW_MUTEX));
        if m.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(w) = FindWindowW(PCWSTR::null(), &HSTRING::from(title)) {
                // Escondida junto al reloj vuelve como estaba, también si era a pantalla completa.
                let _ = ShowWindow(w, if IsIconic(w).as_bool() { SW_RESTORE } else { SW_SHOW });
                let _ = SetForegroundWindow(w);
            }
            return false;
        }
        // El mutex vive hasta que se cierra el proceso.
        true
    }
}

/// ¿Está abierta (o escondida junto al reloj) la ventana de Nexo?
pub fn window_running() -> bool {
    mutex_exists(WINDOW_MUTEX)
}

fn mutex_exists(name: &str) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

/// Segundos desde la última tecla o movimiento de ratón.
pub fn idle_secs() -> u32 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { if GetLastInputInfo(&mut i).as_bool() { GetTickCount().wrapping_sub(i.dwTime) / 1000 } else { 0 } }
}

/// Cierra el icono junto al reloj, dejando que suelte lo suyo. No espera.
pub fn close_tray() {
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    unsafe {
        if let Ok(w) = FindWindowW(windows::core::w!("NexoBandeja"), PCWSTR::null()) {
            let _ = PostMessageW(Some(w), WM_CLOSE, Default::default(), Default::default());
        }
    }
}

/// ¿Está puesto el icono junto al reloj?
pub fn tray_running() -> bool {
    unsafe { FindWindowW(windows::core::w!("NexoBandeja"), PCWSTR::null()) }.is_ok()
}

/// Nombre con el que Windows agrupa las ventanas de este programa.
pub fn set_app_id(id: &str) {
    let _ = unsafe { windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) };
}

/// Ejecuta `exe` con permisos de administrador (Windows pide permiso al usuario) y espera.
/// Devuelve el código de salida. Error `Interrupted` si el usuario dice que no.
pub fn run_elevated(exe: &std::path::Path, args: &str) -> io::Result<u32> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let (verb, file, params) = (HSTRING::from("runas"), HSTRING::from(exe.as_os_str()), HSTRING::from(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelado"));
            }
            return Err(io::Error::other(e));
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        Ok(code)
    }
}

pub use crate::mark::mark_rgba;

/// Cierra los procesos con esos nombres (los del usuario; los de servicios necesitan permiso).
/// Devuelve cuántos seguían abiertos después.
pub fn close_processes(names: &[&str]) -> usize {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};
    let matches = |s: &System| -> Vec<sysinfo::Pid> {
        s.processes()
            .iter()
            .filter(|(_, p)| names.iter().any(|n| p.name().eq_ignore_ascii_case(n)))
            .map(|(pid, _)| *pid)
            .collect()
    };
    let mut s = System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()));
    for pid in matches(&s) {
        if let Some(p) = s.process(pid) {
            p.kill();
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(800));
    s.refresh_processes(ProcessesToUpdate::All, true);
    matches(&s).len()
}

/// Llama a `then` cuando Windows se apaga, se reinicia o cierra la sesión. Windows espera unos segundos a que acabe.
pub fn on_session_end(then: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || session_window(Box::new(then), |_| {}));
}

type Once = Box<dyn FnOnce()>;
thread_local! {
    static SESSION_END: std::cell::RefCell<Option<Once>> = const { std::cell::RefCell::new(None) };
}

/// Solo avisa a las ventanas: hace falta una, aunque no se vea nunca.
fn session_window(then: Once, ready: impl FnOnce(HWND)) {
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    extern "system" fn proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        // Con cero, el apagado se ha cancelado.
        if msg == WM_ENDSESSION && wp.0 != 0 {
            if let Some(f) = SESSION_END.with(|s| s.borrow_mut().take()) {
                f();
            }
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(w, msg, wp, lp) }
    }
    SESSION_END.with(|s| *s.borrow_mut() = Some(then));
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = windows::core::w!("NexoApagado");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: class, ..Default::default() });
        let Ok(w) = CreateWindowExW(WS_EX_TOOLWINDOW, class, PCWSTR::null(), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(inst.into()), None) else { return };
        ready(w);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

const UPDATE_MUTEX: &str = "Local\\NexoActualizando";

/// Lo dice quien cambia los archivos: dura lo que dure su proceso.
pub fn claim_update() {
    let _ = unsafe { windows::Win32::System::Threading::CreateMutexW(None, false, &HSTRING::from(UPDATE_MUTEX)) };
}

/// ¿Se está cerrando Nexo solo para poner la versión nueva?
pub fn updating() -> bool {
    mutex_exists(UPDATE_MUTEX)
}

const QUIT_EVENT: &str = "Local\\NexoSalir";

/// «Salir» del icono: avisa a la ventana de Nexo, aunque esté oculta, de que se cierre del todo.
pub fn ask_quit() {
    signal(QUIT_EVENT)
}

fn signal(name: &str) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    unsafe {
        if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(name)) {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
        }
    }
}

/// Espera a `ask_quit` en un hilo aparte y entonces llama a `then`.
pub fn on_quit(then: impl FnOnce() + Send + 'static) {
    on_signal(QUIT_EVENT, then)
}

const HOME_EVENT: &str = "Local\\NexoInicio";

/// Los iconos junto al reloj abren Nexo en su página de inicio, esté donde esté.
pub fn ask_home() {
    signal(HOME_EVENT)
}

/// Llama a `then` cada vez que alguien usa `ask_home`.
pub fn on_home(then: impl FnMut() + Send + 'static) {
    on_every_signal(HOME_EVENT, then)
}

fn on_every_signal(name: &'static str, mut then: impl FnMut() + Send + 'static) {
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
    std::thread::spawn(move || unsafe {
        if let Ok(e) = CreateEventW(None, false, false, &HSTRING::from(name)) {
            while WaitForSingleObject(e, INFINITE) == WAIT_OBJECT_0 {
                then();
            }
        }
    });
}

fn on_signal(name: &'static str, then: impl FnOnce() + Send + 'static) {
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
    std::thread::spawn(move || unsafe {
        if let Ok(e) = CreateEventW(None, false, false, &HSTRING::from(name)) {
            WaitForSingleObject(e, INFINITE);
            then();
        }
    });
}

const TRAY_ICONS: &str = r"Control Panel\NotifyIconSettings";

/// ¿Hay que sacar el icono de la flecha? Solo si nadie lo ha decidido todavía: si el usuario lo
/// guarda dentro, Windows apunta un 0 y ahí se queda.
fn should_promote(exe: &str, entry_exe: &str, promoted: Option<u32>) -> bool {
    promoted.is_none() && entry_exe.eq_ignore_ascii_case(exe)
}

/// Deja el icono de este programa a la vista, al lado de la flecha. `true` si ha cambiado algo.
pub fn promote_tray_icon(exe: &std::path::Path) -> bool {
    let exe = exe.to_string_lossy();
    let mut changed = false;
    for k in subkeys_of(HKEY_CURRENT_USER, TRAY_ICONS) {
        let path = format!(r"{TRAY_ICONS}\{k}");
        let (mut v, mut len) = (0u32, 4u32);
        let promoted = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(&path), &HSTRING::from("IsPromoted"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len))
        }
        .is_ok()
        .then_some(v);
        let entry = reg_string(HKEY_CURRENT_USER, &path, "ExecutablePath").unwrap_or_default();
        if should_promote(&exe, &entry, promoted) {
            let one = 1u32.to_le_bytes();
            changed |= unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(&path), &HSTRING::from("IsPromoted"), REG_DWORD.0, Some(one.as_ptr() as *const _), 4) }.is_ok();
        }
    }
    changed
}

#[cfg(test)]
mod tray_tests {
    use super::*;

    #[test]
    fn the_icon_is_only_pulled_out_once() {
        assert!(should_promote(r"C:\N\nexo-agent.exe", r"c:\n\NEXO-agent.exe", None));
        assert!(!should_promote(r"C:\N\nexo-agent.exe", r"C:\N\nexo-agent.exe", Some(0)), "el usuario lo guardó en la flecha");
        assert!(!should_promote(r"C:\N\nexo-agent.exe", r"C:\N\nexo-agent.exe", Some(1)));
        assert!(!should_promote(r"C:\N\nexo-agent.exe", r"C:\otro.exe", None));
    }

    #[test]
    fn home_can_be_asked_again_and_again() {
        let (tx, rx) = std::sync::mpsc::channel();
        on_every_signal("Local\\NexoInicioPrueba", move || tx.send(()).unwrap());
        for _ in 0..3 {
            let heard = (0..40).any(|_| {
                signal("Local\\NexoInicioPrueba");
                rx.recv_timeout(std::time::Duration::from_millis(50)).is_ok()
            });
            assert!(heard);
        }
    }

    #[test]
    fn quit_reaches_the_window() {
        let (tx, rx) = std::sync::mpsc::channel();
        // Con otro nombre: las pruebas no deben cerrar el Nexo que esté usando alguien.
        on_signal("Local\\NexoSalirPrueba", move || tx.send(()).unwrap());
        for _ in 0..40 {
            signal("Local\\NexoSalirPrueba");
            if rx.recv_timeout(std::time::Duration::from_millis(50)).is_ok() {
                return;
            }
        }
        panic!("no ha llegado el aviso");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_the_session_is_heard_once_and_only_if_it_is_real() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_ENDSESSION, WM_QUERYENDSESSION};
        static HEARD: AtomicU32 = AtomicU32::new(0);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            session_window(
                Box::new(|| {
                    HEARD.fetch_add(1, Ordering::SeqCst);
                }),
                |w| tx.send(w.0 as usize).unwrap(),
            )
        });
        let w = HWND(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap() as *mut _);
        let send = |m, wp| unsafe { SendMessageW(w, m, Some(WPARAM(wp)), Some(LPARAM(0))) }.0;
        assert_eq!(send(WM_QUERYENDSESSION, 0), 1, "no impide apagar el PC");
        send(WM_ENDSESSION, 0);
        assert_eq!(HEARD.load(Ordering::SeqCst), 0, "apagado cancelado");
        send(WM_ENDSESSION, 1);
        send(WM_ENDSESSION, 1);
        assert_eq!(HEARD.load(Ordering::SeqCst), 1);
    }
}
