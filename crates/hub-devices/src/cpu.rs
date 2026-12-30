//! Uso y frecuencia de la CPU (sysinfo). La temperatura la da el ayudante, si está instalado.

use hub_core::{Device, DeviceId, DeviceStatus, Sensor, SensorKind};
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

pub struct Cpu {
    sys: System,
    name: String,
}

impl Cpu {
    pub fn new() -> Cpu {
        let sys = System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::everything()));
        let name = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_else(|| "Procesador".into());
        Cpu { sys, name }
    }
}

impl Default for Cpu {
    fn default() -> Self {
        Cpu::new()
    }
}

impl Device for Cpu {
    fn id(&self) -> DeviceId {
        DeviceId("cpu".into())
    }
    fn name(&self) -> String {
        self.name.clone()
    }
    fn status(&self) -> DeviceStatus {
        DeviceStatus::Ok
    }
    /// El uso se calcula entre dos llamadas: la ventana la llama cada segundo.
    fn sensors(&mut self) -> Vec<Sensor> {
        self.sys.refresh_cpu_specifics(CpuRefreshKind::everything());
        let mut out = vec![Sensor { label: "Uso total".into(), kind: SensorKind::Percent, value: Some(self.sys.global_cpu_usage()) }];
        let cpus = self.sys.cpus();
        let mhz = cpus.iter().map(|c| c.frequency()).max().unwrap_or(0);
        out.push(Sensor { label: "Frecuencia".into(), kind: SensorKind::Mhz, value: (mhz > 0).then_some(mhz as f32) });
        if let Some(t) = crate::cputemp::read() {
            out.push(Sensor { label: "Temperatura".into(), kind: SensorKind::TempC, value: Some(t) });
        }
        out.extend(cpus.iter().enumerate().map(|(i, c)| Sensor {
            label: format!("Núcleo {}", i + 1),
            kind: SensorKind::Percent,
            value: Some(c.cpu_usage()),
        }));
        self.sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        let gib = |b: u64| b as f32 / (1024.0 * 1024.0 * 1024.0);
        out.push(Sensor { label: "Memoria usada".into(), kind: SensorKind::GiB, value: Some(gib(self.sys.used_memory())) });
        out.push(Sensor { label: "Memoria total".into(), kind: SensorKind::GiB, value: Some(gib(self.sys.total_memory())) });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::Device;

    #[test]
    fn memory_is_reported_like_task_manager() {
        let s = Cpu::new().sensors();
        let get = |l: &str| s.iter().find(|x| x.label == l).and_then(|x| x.value);
        let (used, total) = (get("Memoria usada").expect("usada"), get("Memoria total").expect("total"));
        assert!(total > 1.0 && used > 0.0 && used <= total, "{used} de {total}");
    }

    #[test]
    fn per_core_count_matches() {
        let n = std::thread::available_parallelism().unwrap().get();
        let s = Cpu::new().sensors();
        for i in 1..=n {
            assert!(s.iter().any(|x| x.label == format!("Núcleo {i}")), "falta Núcleo {i}");
        }
        assert!(!s.iter().any(|x| x.label == format!("Núcleo {}", n + 1)));
        assert!(s.iter().any(|x| x.label == "Uso total"));
    }
}
