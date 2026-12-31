//! Icono junto al reloj: clic para abrir Nexo; clic derecho para cambiar de perfil o salir.

use hub_system::battery_icon::Kind;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, NOTIFY_ICON_MESSAGE};
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
/// Cada cuánto se mira si han cambiado las teclas reasignadas en los ajustes.
const REMAP_TIMER: usize = 1;
const REMAP_EVERY_MS: u32 = 2000;

/// Pone en marcha las teclas reasignadas de los ajustes, si han cambiado desde la última vez.
fn sync_remaps() {
    thread_local! { static LAST: std::cell::RefCell<Option<Vec<(u16, u16)>>> = const { std::cell::RefCell::new(None) }; }
    let cfg = hub_core::AppConfig::load(&hub_devices::transport::data_dir());
    let table = hub_core::remap::table(&cfg.remaps);
    LAST.with(|last| {
        if last.borrow().as_ref() == Some(&table) {
            return;
        }
        if let Err(e) = hub_system::remap::sync(table.clone()) {
            crate::log(&format!("no se han podido poner las teclas reasignadas: {e}"));
        }
        *last.borrow_mut() = Some(table);
    });
}
const ID_OPEN: usize = 1;
const ID_EXIT: usize = 2;
const ID_PROFILE: usize = 100;

static mut DRY_RUN: bool = false;
static mut TASKBAR_CREATED: u32 = 0;
static mut ICON: HICON = HICON(std::ptr::null_mut());

fn make_icon() -> HICON {
    icon_from(32, hub_system::system::mark_rgba(32))
}

fn icon_from(n: usize, rgba: Vec<u8>) -> HICON {
    // CreateIcon quiere BGRA y una máscara AND (toda a cero: manda el alfa).
    let mut bgra = rgba;
    for px in bgra.chunks_mut(4) {
        px.swap(0, 2);
    }
    let and = vec![0u8; n * n / 8];
    unsafe {
        let h = GetModuleHandleW(None).unwrap_or_default();
        CreateIcon(Some(h.into()), n as i32, n as i32, 1, 32, and.as_ptr(), bgra.as_ptr()).unwrap_or_default()
    }
}

fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = unsafe { ICON };
    let tip: Vec<u16> = "Nexo".encode_utf16().collect();
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    nid
}

/// Los iconos de batería: (número de icono, nombre, silueta).
const BATTERY_ICONS: [(u32, &str, Kind); 2] = [(2, "Ratón", Kind::Mouse), (3, "Cascos", Kind::Headset)];

thread_local! {
    /// Veces que se ha intentado sacar los iconos de la flecha.
    static PROMOTES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Lo que se está enseñando de cada batería; `None` si su icono no está puesto.
    static SHOWN: std::cell::RefCell<[Option<Option<hub_core::battery::Charge>>; 2]> = const { std::cell::RefCell::new([None; 2]) };
}

/// Pone un icono o lo cambia. Si una barra que no es la de Windows se abre o se cierra, el icono puede seguir puesto
/// (y añadirlo falla) o haber desaparecido (y cambiarlo falla): se prueba lo otro.
fn put(known: bool, mut send: impl FnMut(NOTIFY_ICON_MESSAGE) -> bool) -> bool {
    let (first, then) = if known { (NIM_MODIFY, NIM_ADD) } else { (NIM_ADD, NIM_MODIFY) };
    send(first) || send(then)
}

/// Pone, cambia o quita los iconos de batería según lo último que se sabe.
fn sync_batteries(hwnd: HWND) {
    let now = crate::battery::now();
    SHOWN.with(|shown| {
        for (i, (id, name, kind)) in BATTERY_ICONS.into_iter().enumerate() {
            let want = now.map(|b| if i == 0 { b.mouse } else { b.headset });
            let had = shown.borrow()[i];
            if want == had {
                continue;
            }
            let mut nid = notify_data(hwnd);
            nid.uID = id;
            let done = unsafe {
                match want {
                    None => Shell_NotifyIconW(NIM_DELETE, &nid).as_bool(),
                    Some(v) => {
                        let icon = icon_from(32, hub_system::battery_icon::rgba(32, kind, v));
                        nid.hIcon = icon;
                        nid.szTip = [0; 128];
                        let tip: Vec<u16> = hub_core::battery::tip(name, v).encode_utf16().take(127).collect();
                        nid.szTip[..tip.len()].copy_from_slice(&tip);
                        let ok = put(had.is_some(), |m| Shell_NotifyIconW(m, &nid).as_bool());
                        // Windows se queda con su copia.
                        let _ = DestroyIcon(icon);
                        if had.is_none() {
                            PROMOTES.set(0); // Icono nuevo: también se saca de la flecha.
                        }
                        ok
                    }
                }
            };
            if unsafe { DRY_RUN } {
                crate::log(&format!("batería {name}: {had:?} → {want:?}, icono {}", if done { "bien" } else { "mal" }));
            }
            shown.borrow_mut()[i] = if done { want } else { None };
        }
    });
}

/// La primera vez que se ve el icono, lo saca de la flecha. Windows tarda un poco en apuntarlo.
fn promote_icon() {
    if PROMOTES.get() < 5 {
        PROMOTES.set(PROMOTES.get() + 1);
        if let Ok(exe) = std::env::current_exe() {
            hub_system::system::promote_tray_icon(&exe);
        }
    }
}

fn open_nexo() {
    // Si ya está abierto, que vaya a Inicio (ahí están también las baterías); si no, empieza ahí.
    hub_system::system::ask_home();
    if let Ok(exe) = std::env::current_exe() {
        let nexo = exe.with_file_name("nexo.exe");
        unsafe {
            ShellExecuteW(None, w!("open"), &HSTRING::from(nexo.as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        }
    }
}

fn set_profile(name: String) {
    let dir = hub_devices::transport::data_dir();
    let mut store = hub_core::ProfileStore::load(&dir);
    if store.active == name || !store.profiles.iter().any(|p| p.name == name) {
        return;
    }
    store.active = name;
    if store.save(&dir).is_ok() {
        let dry = unsafe { DRY_RUN };
        std::thread::spawn(move || crate::apply_serial(dry));
    }
}

fn show_menu(hwnd: HWND) {
    let store = hub_core::ProfileStore::load(&hub_devices::transport::data_dir());
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN, w!("Abrir Nexo"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        for (i, p) in store.profiles.iter().enumerate() {
            let flags = if p.name == store.active { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(menu, flags, ID_PROFILE + i, &HSTRING::from(p.name.as_str()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_EXIT, w!("Salir"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, Some(0), hwnd, None).0 as usize;
        let _ = DestroyMenu(menu);
        match cmd {
            ID_OPEN => open_nexo(),
            ID_EXIT => {
                hub_system::system::ask_quit();
                let _ = DestroyWindow(hwnd);
            }
            c if c >= ID_PROFILE => {
                if let Some(p) = store.profiles.get(c - ID_PROFILE) {
                    set_profile(p.name.clone());
                }
            }
            _ => {}
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == TASKBAR_CREATED && msg != 0 {
            // Explorer se ha reiniciado: vuelve a poner los iconos.
            SHOWN.with(|s| *s.borrow_mut() = [None; 2]);
            put(false, |m| Shell_NotifyIconW(m, &notify_data(hwnd)).as_bool());
            return LRESULT(0);
        }
        if crate::lights::is_wake(msg, wp.0) {
            crate::lights::woke(DRY_RUN);
            return LRESULT(1);
        }
        match msg {
            WM_TRAY => {
                match lp.0 as u32 {
                    WM_LBUTTONUP => open_nexo(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_TIMER if wp.0 == REMAP_TIMER => {
                if !DRY_RUN {
                    promote_icon();
                    sync_remaps();
                }
                sync_batteries(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = hub_system::remap::sync(vec![]);
                for id in [1, 2, 3] {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &NOTIFYICONDATAW { uID: id, ..notify_data(hwnd) });
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub fn run(dry_run: bool) {
    unsafe {
        // La prueba convive con el icono de verdad.
        let _m = CreateMutexW(None, false, if dry_run { w!("Local\\NexoBandejaPrueba") } else { w!("Local\\NexoBandeja") });
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return; // Ya hay un icono.
        }
        DRY_RUN = dry_run;
        TASKBAR_CREATED = RegisterWindowMessageW(w!("TaskbarCreated"));
        ICON = make_icon();
        let inst = GetModuleHandleW(None).unwrap_or_default();
        // Ventana de herramienta: Windows no la enseña nunca en la barra de tareas.
        let class = w!("NexoBandeja");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("Nexo"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(inst.into()), None) else {
            crate::log("no se ha podido crear el icono de la bandeja");
            return;
        };
        put(false, |m| Shell_NotifyIconW(m, &notify_data(hwnd)).as_bool());
        if !dry_run {
            // Las teclas reasignadas viven aquí: este proceso está abierto siempre.
            sync_remaps();
        }
        crate::battery::watch(dry_run);
        crate::cooling::watch(dry_run);
        crate::lights::watch(dry_run);
        crate::update::watch(dry_run);
        if !dry_run {
            hub_system::system::on_session_end(|| {
                hub_devices::govee::switch_off();
            });
        }
        SetTimer(Some(hwnd), REMAP_TIMER, REMAP_EVERY_MS, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        crate::cooling::stop();
        if !dry_run && !hub_system::system::updating() {
            hub_devices::govee::switch_off();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_is_put_whatever_the_taskbar_remembers() {
        for known in [true, false] {
            for there in [true, false] {
                // Como Windows: añadir uno que ya está falla, y cambiar uno que no está, también.
                assert!(put(known, |m| (m == NIM_MODIFY) == there), "known={known} there={there}");
            }
        }
        assert!(!put(true, |_| false), "sin barra no hay icono");
    }
}
