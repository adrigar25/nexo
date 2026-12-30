//! Reasignación de teclas y botones en Windows: un gancho de bajo nivel retiene la pulsación y
//! manda otra. Vive en el proceso que lo instala y desaparece con él; no escribe en los aparatos.

use hub_core::remap::{decide, extended, Action};
use std::cell::Cell;
use std::sync::RwLock;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static TABLE: RwLock<Vec<(u16, u16)>> = RwLock::new(Vec::new());

thread_local! {
    /// (teclado, ratón): los ganchos pertenecen al hilo que los puso.
    static HOOKS: Cell<(Option<HHOOK>, Option<HHOOK>)> = const { Cell::new((None, None)) };
}

fn is_mouse(vk: u16) -> bool {
    (0x04..=0x06).contains(&vk)
}

/// Pone la tabla en marcha (ver `hub_core::remap::table`). Hay que llamarla siempre desde el mismo
/// hilo, y ese hilo tiene que atender mensajes de Windows. Con la tabla vacía no queda ningún
/// gancho puesto; el del ratón solo se pone si hay algún botón cambiado.
pub fn sync(table: Vec<(u16, u16)>) -> Result<(), String> {
    let want_kb = table.iter().any(|(from, _)| !is_mouse(*from));
    let want_mouse = table.iter().any(|(from, _)| is_mouse(*from));
    *TABLE.write().map_err(|e| e.to_string())? = table;
    HOOKS.with(|h| unsafe {
        let (mut kb, mut mouse) = h.get();
        let inst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let fit = |slot: &mut Option<HHOOK>, want: bool, id: WINDOWS_HOOK_ID, f: HOOKPROC| -> Result<(), String> {
            match (*slot, want) {
                (None, true) => *slot = Some(SetWindowsHookExW(id, f, Some(inst.into()), 0).map_err(|e| e.to_string())?),
                (Some(hook), false) => {
                    let _ = UnhookWindowsHookEx(hook);
                    *slot = None;
                }
                _ => {}
            }
            Ok(())
        };
        let r = fit(&mut kb, want_kb, WH_KEYBOARD_LL, Some(kb_proc)).and_then(|_| fit(&mut mouse, want_mouse, WH_MOUSE_LL, Some(mouse_proc)));
        h.set((kb, mouse));
        r
    })
}

fn action(vk: u16, injected: bool) -> Action {
    // Si la tabla se está cambiando justo ahora, la pulsación pasa tal cual: nunca se bloquea el teclado.
    TABLE.try_read().map(|t| decide(&t, vk, injected)).unwrap_or(Action::Pass)
}

unsafe extern "system" fn kb_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let up = k.flags.0 & LLKHF_UP.0 != 0;
        match action(k.vkCode as u16, k.flags.0 & LLKHF_INJECTED.0 != 0) {
            Action::Pass => {}
            Action::Swallow => return LRESULT(1),
            Action::Send(to) => {
                send(to, up);
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        let x = if (m.mouseData >> 16) & 0xFFFF == 1 { 0x05 } else { 0x06 };
        let press = match wp.0 as u32 {
            WM_MBUTTONDOWN => Some((0x04, false)),
            WM_MBUTTONUP => Some((0x04, true)),
            WM_XBUTTONDOWN => Some((x, false)),
            WM_XBUTTONUP => Some((x, true)),
            _ => None,
        };
        if let Some((vk, up)) = press {
            match action(vk, m.flags & LLMHF_INJECTED != 0) {
                Action::Pass => {}
                Action::Swallow => return LRESULT(1),
                Action::Send(to) => {
                    send(to, up);
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// Manda la pulsación (o la suelta) de `to`. Lleva la marca de «generada por un programa», así
/// que el gancho la deja pasar.
fn send(to: u16, up: bool) {
    let input = if is_mouse(to) {
        let (flags, data) = match (to, up) {
            (0x04, false) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (0x04, true) => (MOUSEEVENTF_MIDDLEUP, 0),
            (_, false) => (MOUSEEVENTF_XDOWN, to as u32 - 4),
            (_, true) => (MOUSEEVENTF_XUP, to as u32 - 4),
        };
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, mouseData: data as _, ..Default::default() } } }
    } else {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        if extended(to) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        // Con el código de tecla física además del virtual: muchos juegos solo miran ese.
        let scan = unsafe { MapVirtualKeyW(to as u32, MAPVK_VK_TO_VSC) } as u16;
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(to), wScan: scan, dwFlags: flags, ..Default::default() } } }
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

/// La primera de `vks` que esté pulsada ahora mismo, para elegir una tecla pulsándola.
pub fn pressed(vks: impl Iterator<Item = u16>) -> Option<u16> {
    vks.into_iter().find(|vk| unsafe { GetAsyncKeyState(*vk as i32) } as u16 & 0x8000 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "pone y quita un gancho de verdad en este PC (F13→F14, un instante)"]
    fn hooks_go_on_and_come_off() {
        let on = || HOOKS.with(|h| (h.get().0.is_some(), h.get().1.is_some()));
        sync(vec![(0x7C, 0x7D)]).unwrap();
        assert_eq!(on(), (true, false), "sin botones cambiados, el ratón no se toca");
        sync(vec![(0x7C, 0x7D), (0x05, 0xAF)]).unwrap();
        assert_eq!(on(), (true, true));
        sync(vec![(0x05, 0xAF)]).unwrap();
        assert_eq!(on(), (false, true));
        sync(vec![]).unwrap();
        assert_eq!(on(), (false, false));
        assert_eq!(pressed([0x7C].into_iter()), None);
    }
}
