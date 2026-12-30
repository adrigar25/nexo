//! Candado de hardware compartido entre la ventana y el agente: nunca escriben a la vez.

use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

pub const NAME: &str = r"Local\NexoHardware";

pub struct HardwareLock(HANDLE);

/// Espera hasta `timeout_ms` a tener el candado `name`. `None` si no llega a tiempo.
pub fn acquire(name: &str, timeout_ms: u32) -> Option<HardwareLock> {
    unsafe {
        let h = CreateMutexW(None, false, &HSTRING::from(name)).ok()?;
        let r = WaitForSingleObject(h, timeout_ms);
        // Abandonado = el otro proceso murió con él: ya es nuestro.
        if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
            Some(HardwareLock(h))
        } else {
            let _ = CloseHandle(h);
            None
        }
    }
}

/// El candado de Nexo, esperando hasta 10 s.
pub fn hardware() -> Option<HardwareLock> {
    acquire(NAME, 10_000)
}

impl Drop for HardwareLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_writer_waits_for_the_first() {
        let name = r"Local\NexoHardwareTest";
        let held = acquire(name, 1000).expect("el primero lo tiene");
        let other = std::thread::spawn(move || acquire(name, 50).is_some());
        assert!(!other.join().unwrap(), "otro hilo no puede mientras lo tiene el primero");
        drop(held);
        let other = std::thread::spawn(move || acquire(name, 1000).is_some());
        assert!(other.join().unwrap(), "al soltarlo, el otro ya puede");
    }
}
