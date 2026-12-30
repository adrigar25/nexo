//! Fondo Acrylic de Windows 11 y lectura del registro.

use crate::theme::RegRead;
use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

/// Lee el registro del usuario (solo lectura).
pub struct UserRegistry;

impl RegRead for UserRegistry {
    fn dword(&self, path: &str, name: &str) -> Option<u32> {
        let mut v = 0u32;
        let mut len = 4u32;
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                &HSTRING::from(name),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut v as *mut u32 as *mut _),
                Some(&mut len),
            )
        };
        r.is_ok().then_some(v)
    }
}

/// Modo oscuro, esquinas redondeadas y Acrylic. `false` si Windows no lo acepta.
pub fn enable_acrylic(hwnd: HWND) -> bool {
    let set = |attr, value: i32| unsafe {
        DwmSetWindowAttribute(hwnd, attr, &value as *const i32 as *const _, 4).is_ok()
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
    set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW.0)
}

fn window(h: isize) -> Option<HWND> {
    (h != 0).then_some(HWND(h as *mut _))
}

/// ¿Se ve la ventana? Se le pregunta a Windows porque el icono del reloj la enseña desde fuera.
pub fn is_visible(h: isize) -> bool {
    window(h).is_none_or(|w| unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(w) }.as_bool())
}

/// Invisible aunque Windows la dé por mostrada: para arrancar escondida sin un parpadeo.
pub fn cloak(h: isize, on: bool) {
    use windows::Win32::Graphics::Dwm::DWMWA_CLOAK;
    if let Some(w) = window(h) {
        let v = on as i32;
        let _ = unsafe { DwmSetWindowAttribute(w, DWMWA_CLOAK, &v as *const i32 as *const _, 4) };
    }
}

pub fn hide(h: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    if let Some(w) = window(h) {
        let _ = unsafe { ShowWindow(w, SW_HIDE) };
    }
}
