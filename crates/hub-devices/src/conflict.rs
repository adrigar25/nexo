//! Detección de apps oficiales abiertas.

use hub_core::OfficialApp;

/// Fuente de la lista de procesos (real o falsa en tests).
pub trait ProcessList {
    fn running(&self) -> Vec<String>;
}

/// Procesos reales del sistema.
pub struct SystemProcesses;

impl ProcessList for SystemProcesses {
    fn running(&self) -> Vec<String> {
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        use sysinfo::{ProcessRefreshKind, RefreshKind, System};
        // La lista vale un segundo: con las animaciones se pregunta muchas veces seguidas.
        static CACHE: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
        let mut c = CACHE.lock().unwrap();
        if let Some((at, list)) = c.as_ref() {
            if at.elapsed() < Duration::from_secs(1) {
                return list.clone();
            }
        }
        let sys = System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()));
        let list: Vec<String> = sys.processes().values().map(|p| p.name().to_string_lossy().into_owned()).collect();
        *c = Some((Instant::now(), list.clone()));
        list
    }
}

/// Si alguna app oficial de `app` está abierta, devuelve su nombre.
pub fn blocking_app(app: &'static OfficialApp, procs: &dyn ProcessList) -> Option<&'static str> {
    let running = procs.running();
    let open = app
        .process_names
        .iter()
        .any(|want| running.iter().any(|r| r.eq_ignore_ascii_case(want)));
    open.then_some(app.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::G_HUB;

    struct FakeProcs(Vec<String>);
    impl ProcessList for FakeProcs {
        fn running(&self) -> Vec<String> {
            self.0.clone()
        }
    }

    #[test]
    fn the_msi_light_keeper_counts_as_msi_center() {
        // LEDKeeper2 sigue mandando colores a la placa con la ventana de MSI Center cerrada.
        let p = FakeProcs(vec!["LEDKeeper2.exe".into()]);
        assert_eq!(blocking_app(&crate::apps::MSI_CENTER, &p), Some("MSI Center"));
    }

    #[test]
    fn blocks_when_process_running() {
        let p = FakeProcs(vec!["explorer.exe".into(), "LGHUB.exe".into()]);
        assert_eq!(blocking_app(&G_HUB, &p), Some("Logitech G HUB"));
    }

    #[test]
    fn allows_when_absent() {
        let p = FakeProcs(vec!["explorer.exe".into()]);
        assert_eq!(blocking_app(&G_HUB, &p), None);
    }
}
