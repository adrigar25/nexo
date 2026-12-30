#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Ayudante de las luces de la RAM (G.Skill Trident Z RGB en placas MSI).
//!
//! Va aparte porque la pieza de Mystic Light que sabe hablar con ellas es de 32 bits y pide
//! administrador. Lo único que acepta es «pon este color» por una tubería local: Nexo sigue sin
//! permisos especiales. Se compila con `--target i686-pc-windows-msvc`.
//!
//! Mensaje: 4 bytes, `C r g b` (color) o `P 0 0 0` (¿estás?). Respuesta: 1 byte (`OK`…).

use std::time::{Duration, Instant, SystemTime};

pub const OK: u8 = 0;
/// Mystic Light (u otra app de luces) está abierta: no se escribe nada.
pub const BLOCKED: u8 = 1;
pub const FAILED: u8 = 2;

/// Tras tanto tiempo sin mensajes (o con el PC suspendido) se vuelven a preparar los módulos.
const STALE: Duration = Duration::from_secs(20);
/// Programas que también escriben en el chip de luces.
const RIVALS: [&str; 6] = ["LEDKeeper2.exe", "MSI Center.exe", "MSI.CentralServer.exe", "Mystic_Light_Service.exe", "LightKeeperService.exe", "OpenRGB.exe"];

/// Lo que sabe hacer la pieza de MSI.
pub trait Ram {
    fn prepare(&mut self) -> bool;
    fn colour(&mut self, r: u8, g: u8, b: u8) -> bool;
}

/// Decide qué hacer con cada mensaje.
pub struct Desk<R: Ram> {
    ram: R,
    /// Último mensaje con los módulos listos; `None` = hay que preparar los módulos.
    last: Option<SystemTime>,
}

impl<R: Ram> Desk<R> {
    pub fn new(ram: R) -> Desk<R> {
        Desk { ram, last: None }
    }

    fn fresh(&self, now: SystemTime) -> bool {
        self.last.is_some_and(|l| now.duration_since(l).is_ok_and(|d| d < STALE))
    }

    pub fn handle(&mut self, msg: [u8; 4], rival: bool, now: SystemTime) -> u8 {
        if rival {
            // Al cerrarse habrá dejado los módulos a su manera.
            self.last = None;
            return BLOCKED;
        }
        match msg {
            [b'P', ..] => {
                // Sigue habiendo alguien al otro lado y el PC no se ha dormido: siguen preparados.
                if self.fresh(now) {
                    self.last = Some(now);
                }
                OK
            }
            [b'C', r, g, b] => {
                if !self.fresh(now) && !self.ram.prepare() {
                    self.last = None;
                    return FAILED;
                }
                if self.ram.colour(r, g, b) {
                    self.last = Some(now);
                    OK
                } else {
                    self.last = None;
                    FAILED
                }
            }
            _ => FAILED,
        }
    }
}

mod mbapi {
    //! `MBAPI_x86.dll` de MSI Center, con las mismas llamadas y en el mismo orden que Mystic Light.
    use windows::core::{HSTRING, PCSTR, PCWSTR};
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};

    const DIR: &str = r"C:\Program Files (x86)\MSI\MSI Center\Mystic Light";
    const STATIC: i32 = 1;

    type CheckBoard = unsafe extern "system" fn(PCWSTR, PCWSTR, PCWSTR, PCWSTR) -> i32;
    type DdrType = unsafe extern "system" fn(i32) -> i32;
    type Initial = unsafe extern "system" fn() -> i32;
    type Change = unsafe extern "system" fn(i32, i32, i32, i32, u32) -> i32;

    struct Api {
        ddr_type: DdrType,
        initial: Initial,
        change: Change,
    }

    #[derive(Default)]
    pub struct Mbapi(Option<Api>);

    // Los punteros son de una DLL que no se descarga nunca; el uso va siempre tras un candado.
    unsafe impl Send for Mbapi {}

    fn load() -> Option<Api> {
        std::env::set_current_dir(DIR).ok()?;
        unsafe {
            let h: HMODULE = LoadLibraryExW(&HSTRING::from(format!(r"{DIR}\Lib\MBAPI_x86.dll")), None, LOAD_WITH_ALTERED_SEARCH_PATH).ok()?;
            let f = |n: &'static [u8]| GetProcAddress(h, PCSTR(n.as_ptr()));
            // Unas funciones se exportan con el nombre a secas y otras como `_Nombre@bytes`.
            let check: CheckBoard = std::mem::transmute(f(b"CheckMBVersion\0").or_else(|| f(b"CheckMBVersionW\0")).or_else(|| f(b"_CheckMBVersion@16\0"))?);
            let api = Api {
                ddr_type: std::mem::transmute(f(b"InitialDDRTIMING\0").or_else(|| f(b"_InitialDDRTIMING@4\0"))?),
                initial: std::mem::transmute(f(b"GSKDDR_Initial\0").or_else(|| f(b"_GSKDDR_Initial@0\0"))?),
                change: std::mem::transmute(f(b"GSKDDR_Change\0").or_else(|| f(b"_GSKDDR_Change@20\0"))?),
            };
            let s = [HSTRING::from("MS-7C56"), HSTRING::from("1."), HSTRING::from("MPG B550 GAMING PLUS"), HSTRING::from("T")];
            (check(PCWSTR(s[0].as_ptr()), PCWSTR(s[1].as_ptr()), PCWSTR(s[2].as_ptr()), PCWSTR(s[3].as_ptr())) != 0).then_some(api)
        }
    }

    impl super::Ram for Mbapi {
        fn prepare(&mut self) -> bool {
            let first = self.0.is_none();
            if first {
                self.0 = load();
            }
            let Some(a) = &self.0 else { return false };
            // Reconocer el tipo de memoria solo hace falta una vez; sin eso, `GSKDDR_Initial` falla.
            if first && unsafe { (a.ddr_type)(1) } == 0 {
                self.0 = None;
                return false;
            }
            unsafe { (a.initial)() != 0 }
        }
        fn colour(&mut self, r: u8, g: u8, b: u8) -> bool {
            // Devuelve 0 también cuando va bien, así que no dice nada.
            self.0.as_ref().map(|a| unsafe { (a.change)(STATIC, r as i32, g as i32, b as i32, 0) }).is_some()
        }
    }
}

/// ¿Hay otro programa escribiendo en las luces de la RAM? Se mira una vez por segundo.
fn is_rival(name: &str) -> bool {
    RIVALS.iter().any(|r| r.eq_ignore_ascii_case(name))
}

fn rival_open(cache: &mut Option<(Instant, bool)>) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    if let Some((at, v)) = cache {
        if at.elapsed() < Duration::from_secs(1) {
            return *v;
        }
    }
    let mut found = false;
    unsafe {
        // Si no se puede mirar, mejor no escribir.
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return true };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..n]);
            found |= is_rival(&name);
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    *cache = Some((Instant::now(), found));
    found
}

fn serve() -> windows::core::Result<()> {
    use std::sync::{Arc, Mutex};
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::*;

    let mut sd = PSECURITY_DESCRIPTOR::default();
    // Sistema y administradores, todo; quien ha iniciado sesión, solo leer y escribir mensajes.
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12019b;;;IU)S:(ML;;NW;;;ME)"), SDDL_REVISION_1, &mut sd, None)? };
    let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
    let desk = Arc::new(Mutex::new((Desk::new(mbapi::Mbapi::default()), None)));
    let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
    loop {
        let h = unsafe {
            CreateNamedPipeW(w!(r"\\.\pipe\nexo-ram"), PIPE_ACCESS_DUPLEX | first, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 4, 16, 16, 0, Some(&sa))
        };
        if h.is_invalid() {
            if first.0 != 0 {
                return Err(windows::core::Error::from_thread()); // Ya hay otro ayudante.
            }
            std::thread::sleep(Duration::from_millis(500)); // Cuatro clientes a la vez: se espera.
            continue;
        }
        first = Default::default();
        // Si el cliente entró antes de esta llamada da error, pero ya está conectado: leer lo dirá.
        let _ = unsafe { ConnectNamedPipe(h, None) };
        let (h, desk) = (h.0 as usize, desk.clone());
        std::thread::spawn(move || {
            let h = HANDLE(h as *mut _);
            let (mut msg, mut n) = ([0u8; 4], 0u32);
            while unsafe { ReadFile(h, Some(&mut msg), Some(&mut n), None) }.is_ok() && n == 4 {
                let mut g = desk.lock().unwrap_or_else(|e| e.into_inner());
                let rival = rival_open(&mut g.1);
                let answer = g.0.handle(msg, rival, SystemTime::now());
                drop(g);
                if unsafe { WriteFile(h, Some(&[answer]), None, None) }.is_err() {
                    break;
                }
            }
            let _ = unsafe { CloseHandle(h) };
        });
    }
}

fn main() {
    if serve().is_err() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        calls: Vec<String>,
        broken: bool,
    }
    impl Ram for Fake {
        fn prepare(&mut self) -> bool {
            self.calls.push("preparar".into());
            !self.broken
        }
        fn colour(&mut self, r: u8, g: u8, b: u8) -> bool {
            self.calls.push(format!("{r},{g},{b}"));
            true
        }
    }
    fn at(s: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(s)
    }

    #[test]
    fn prepares_once_and_again_after_a_pause() {
        let mut d = Desk::new(Fake::default());
        assert_eq!(d.handle(*b"P\0\0\0", false, at(0)), OK);
        assert!(d.ram.calls.is_empty(), "preguntar no toca los módulos");
        d.handle([b'C', 255, 0, 0], false, at(1));
        d.handle([b'C', 0, 0, 255], false, at(2));
        d.handle([b'C', 1, 2, 3], false, at(500));
        assert_eq!(d.ram.calls, ["preparar", "255,0,0", "0,0,255", "preparar", "1,2,3"]);
    }

    #[test]
    fn never_writes_while_mystic_light_is_open() {
        let mut d = Desk::new(Fake::default());
        assert_eq!(d.handle([b'C', 9, 9, 9], true, at(0)), BLOCKED);
        assert!(d.ram.calls.is_empty());
        d.handle([b'C', 9, 9, 9], false, at(1));
        d.handle([b'C', 9, 9, 9], true, at(2));
        d.handle([b'C', 9, 9, 9], false, at(3));
        assert_eq!(d.ram.calls, ["preparar", "9,9,9", "preparar", "9,9,9"], "al cerrarse se preparan de nuevo");
    }

    #[test]
    fn pings_keep_the_modules_ready() {
        let mut d = Desk::new(Fake::default());
        d.handle([b'C', 1, 1, 1], false, at(0));
        for s in 1..100 {
            d.handle(*b"P\0\0\0", false, at(s));
        }
        d.handle([b'C', 2, 2, 2], false, at(100));
        assert_eq!(d.ram.calls, ["preparar", "1,1,1", "2,2,2"], "con Nexo abierto no se preparan otra vez");
    }

    #[test]
    fn every_msi_light_program_counts_as_a_rival() {
        for p in ["LEDKeeper2.exe", "MSI Center.exe", "msi.centralserver.exe", "Mystic_Light_Service.exe", "LightKeeperService.exe", "OpenRGB.exe"] {
            assert!(is_rival(p), "{p}");
        }
        assert!(!is_rival("nexo.exe"));
    }

    #[test]
    fn a_failed_start_or_a_strange_message_writes_no_colour() {
        let mut d = Desk::new(Fake { broken: true, ..Default::default() });
        assert_eq!(d.handle([b'C', 9, 9, 9], false, at(0)), FAILED);
        assert_eq!(d.ram.calls, ["preparar"]);
        let mut d = Desk::new(Fake::default());
        assert_eq!(d.handle([b'X', 9, 9, 9], false, at(0)), FAILED);
        assert!(d.ram.calls.is_empty());
    }
}
