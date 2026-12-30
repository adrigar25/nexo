#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Ayudante de la temperatura del procesador (AMD Ryzen).
//!
//! Va aparte porque la biblioteca de AMD (Ryzen Master SDK, la que instala MSI Center) pide
//! administrador. Solo lee: aquí no hay ninguna llamada que cambie nada del procesador, y por la
//! tubería lo único que se puede hacer es preguntar la temperatura.
//!
//! Mensaje: 1 byte cualquiera. Respuesta: 2 bytes, décimas de °C (i16 LE); `i16::MIN` = no se sabe.

use std::time::{Duration, Instant};

const UNKNOWN: i16 = i16::MIN;
/// Como mucho se le pregunta al procesador dos veces por segundo.
const EVERY: Duration = Duration::from_millis(500);
/// Tras un fallo se espera antes de volver a intentarlo.
const RETRY: Duration = Duration::from_secs(5);

fn encode(t: Option<f64>) -> i16 {
    t.filter(|t| (1.0..=125.0).contains(t)).map_or(UNKNOWN, |t| (t * 10.0).round() as i16)
}

/// Guarda la última lectura para no preguntar de más.
struct Desk<F: FnMut() -> Option<f64>> {
    read: F,
    last: Option<(Instant, i16)>,
}

impl<F: FnMut() -> Option<f64>> Desk<F> {
    fn ask(&mut self, now: Instant) -> i16 {
        if let Some((at, v)) = self.last {
            if now.saturating_duration_since(at) < if v == UNKNOWN { RETRY } else { EVERY } {
                return v;
            }
        }
        let v = encode((self.read)());
        self.last = Some((now, v));
        v
    }
}

mod amd {
    //! Solo las funciones de lectura que hacen falta, por su puesto en las tablas de `IPlatform.h`,
    //! `IDeviceManager.h`, `IDevice.h` e `ICPUEx.h` (SDK 3.0).

    use std::ffi::c_void;
    use windows::core::{s, HSTRING};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};

    const DIR: &str = r"C:\Program Files\AMD\RyzenMasterSDK\bin";
    type Obj = *mut c_void;

    /// Función número `slot` de la tabla del objeto.
    unsafe fn method(o: Obj, slot: usize) -> *const c_void {
        *(*(o as *const *const *const c_void)).add(slot)
    }

    pub struct Cpu(Obj);
    // Solo se usa desde un hilo a la vez (detrás de un candado).
    unsafe impl Send for Cpu {}

    impl Cpu {
        pub fn open() -> Result<Cpu, &'static str> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let _device = LoadLibraryExW(&HSTRING::from(format!(r"{DIR}\Device.dll")), None, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(|_| "falta Device.dll")?;
                let h = LoadLibraryExW(&HSTRING::from(format!(r"{DIR}\Platform.dll")), None, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(|_| "falta Platform.dll")?;
                let get: extern "C" fn() -> Obj = std::mem::transmute(GetProcAddress(h, s!("GetPlatform")).ok_or("Platform.dll no es la esperada")?);
                let platform = get();
                if platform.is_null() {
                    return Err("sin plataforma");
                }
                let init: extern "C" fn(Obj, *const u8, bool) -> bool = std::mem::transmute(method(platform, 0));
                if !init(platform, std::ptr::null(), true) {
                    return Err("AMD no arranca (¿sin administrador?)");
                }
                let manager: extern "C" fn(Obj) -> Obj = std::mem::transmute(method(platform, 2));
                let manager = manager(platform);
                // Con (0, 0) las dos versiones de GetDevice dan el primer aparato: el procesador.
                let device: extern "C" fn(Obj, i32, u32) -> Obj = std::mem::transmute(method(manager, 2));
                let cpu = device(manager, 0, 0);
                if cpu.is_null() {
                    return Err("AMD no ve el procesador");
                }
                let kind: extern "C" fn(Obj) -> i32 = std::mem::transmute(method(cpu, 7));
                if kind(cpu) != 0 {
                    return Err("no es el procesador");
                }
                Ok(Cpu(cpu))
            }
        }

        pub fn cores(&self) -> Option<u32> {
            let mut n = 0u32;
            let f: extern "C" fn(Obj, *mut u32) -> i32 = unsafe { std::mem::transmute(method(self.0, 14)) };
            (f(self.0, &mut n) == 0 && (1..=128).contains(&n)).then_some(n)
        }

        fn simple(&self) -> Option<f64> {
            let mut t = -1.0f64;
            let f: extern "C" fn(Obj, *mut f64) -> i32 = unsafe { std::mem::transmute(method(self.0, 44)) };
            (f(self.0, &mut t) == 0).then_some(t)
        }

        /// En los más nuevos la temperatura viene con el resto de medidas (`CPUParameters`).
        fn full(&self) -> Option<f64> {
            const TEMPERATURE: usize = 64;
            let n = self.cores()?;
            let (mut a, mut b, mut c) = (vec![0f64; 256], vec![0f64; 256], vec![0u8; 256]);
            let mut p = [0u64; 128];
            p[1] = n as u64;
            p[2] = a.as_mut_ptr() as u64;
            p[3] = b.as_mut_ptr() as u64;
            p[4] = c.as_mut_ptr() as u64;
            let f: extern "C" fn(Obj, *mut u64) -> i32 = unsafe { std::mem::transmute(method(self.0, 17)) };
            (f(self.0, p.as_mut_ptr()) == 0).then(|| f64::from_bits(p[TEMPERATURE / 8]))
        }

        pub fn temperature(&self) -> Option<f64> {
            let ok = |t: &f64| (1.0..=125.0).contains(t);
            self.simple().filter(ok).or_else(|| self.full().filter(ok))
        }
    }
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
    // Sistema y administradores, todo; quien ha iniciado sesión, solo preguntar.
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12019b;;;IU)S:(ML;;NW;;;ME)"), SDDL_REVISION_1, &mut sd, None)? };
    let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
    let mut cpu: Option<amd::Cpu> = None;
    let read = move || {
        if cpu.is_none() {
            cpu = amd::Cpu::open().ok();
        }
        cpu.as_ref()?.temperature()
    };
    let desk = Arc::new(Mutex::new(Desk { read, last: None }));
    let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
    loop {
        let h = unsafe {
            CreateNamedPipeW(w!(r"\\.\pipe\nexo-cpu"), PIPE_ACCESS_DUPLEX | first, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 4, 16, 16, 0, Some(&sa))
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
            let (mut msg, mut n) = ([0u8; 1], 0u32);
            while unsafe { ReadFile(h, Some(&mut msg), Some(&mut n), None) }.is_ok() && n == 1 {
                let v = desk.lock().unwrap_or_else(|e| e.into_inner()).ask(Instant::now());
                if unsafe { WriteFile(h, Some(&v.to_le_bytes()), None, None) }.is_err() {
                    break;
                }
            }
            let _ = unsafe { CloseHandle(h) };
        });
    }
}

/// `--prueba fichero`: apunta lo que se lee durante unos segundos y termina.
fn probe(out: &str) {
    let mut text = String::new();
    match amd::Cpu::open() {
        Err(e) => text = format!("error: {e}\n"),
        Ok(c) => {
            text += &format!("núcleos: {:?}\n", c.cores());
            for _ in 0..10 {
                text += &format!("temperatura: {:?}\n", c.temperature());
                std::thread::sleep(EVERY);
            }
        }
    }
    let _ = std::fs::write(out, text);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, out] = &args[..] {
        if flag == "--prueba" {
            return probe(out);
        }
    }
    if serve().is_err() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_readings_are_unknown() {
        assert_eq!(encode(Some(47.26)), 473);
        for bad in [None, Some(f64::NAN), Some(-1.0), Some(0.0), Some(300.0)] {
            assert_eq!(encode(bad), UNKNOWN);
        }
    }

    #[test]
    fn asks_the_processor_only_now_and_then() {
        let n = std::cell::Cell::new(0);
        let t = Instant::now();
        let mut d = Desk { read: || { n.set(n.get() + 1); (n.get() != 2).then_some(50.0) }, last: None };
        assert_eq!((d.ask(t), d.ask(t + Duration::from_millis(100))), (500, 500));
        assert_eq!(n.get(), 1);
        assert_eq!(d.ask(t + Duration::from_secs(1)), UNKNOWN);
        assert_eq!(d.ask(t + Duration::from_secs(3)), UNKNOWN);
        assert_eq!(n.get(), 2, "tras un fallo espera más");
        assert_eq!(d.ask(t + Duration::from_secs(7)), 500);
    }
}
