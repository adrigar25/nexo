//! Sensores de la GPU NVIDIA por NVML (nvml.dll del controlador, cargada en tiempo de ejecución).

use crate::apps::NVIDIA_APP;
use hub_core::{Device, DeviceId, DeviceStatus, OfficialApp, Sensor, SensorKind};
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::error::NvmlError;
use nvml_wrapper::Nvml;

pub struct NvidiaGpu {
    nvml: Nvml,
    name: String,
    status: DeviceStatus,
}

impl NvidiaGpu {
    /// `None` si NVML no carga (controlador ausente o actualizándose) o no hay GPU.
    pub fn from_loader(load: impl FnOnce() -> Result<Nvml, NvmlError>) -> Option<NvidiaGpu> {
        let nvml = load().ok()?;
        let name = nvml.device_by_index(0).ok()?.name().unwrap_or_else(|_| "GPU NVIDIA".into());
        Some(NvidiaGpu { nvml, name, status: DeviceStatus::Ok })
    }
}

pub fn detect_gpu() -> Option<NvidiaGpu> {
    NvidiaGpu::from_loader(Nvml::init)
}

impl Device for NvidiaGpu {
    fn id(&self) -> DeviceId {
        DeviceId("gpu-nvidia-0".into())
    }
    fn name(&self) -> String {
        self.name.clone()
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    fn sensors(&mut self) -> Vec<Sensor> {
        let s = |label: &str, kind, value: Option<f32>| Sensor { label: label.into(), kind, value };
        let Ok(d) = self.nvml.device_by_index(0) else {
            self.status = DeviceStatus::Disconnected;
            return ["Temperatura", "Uso", "Reloj gráfico", "Reloj memoria", "VRAM usada", "VRAM total", "Consumo", "Ventilador"]
                .iter()
                .map(|l| s(l, SensorKind::Percent, None))
                .collect();
        };
        self.status = DeviceStatus::Ok;
        let mem = d.memory_info().ok();
        let mib = |b: u64| (b / (1024 * 1024)) as f32;
        vec![
            s("Temperatura", SensorKind::TempC, d.temperature(TemperatureSensor::Gpu).ok().map(|v| v as f32)),
            s("Uso", SensorKind::Percent, d.utilization_rates().ok().map(|u| u.gpu as f32)),
            s("Reloj gráfico", SensorKind::Mhz, d.clock_info(Clock::Graphics).ok().map(|v| v as f32)),
            s("Reloj memoria", SensorKind::Mhz, d.clock_info(Clock::Memory).ok().map(|v| v as f32)),
            s("VRAM usada", SensorKind::MiB, mem.as_ref().map(|m| mib(m.used))),
            s("VRAM total", SensorKind::MiB, mem.as_ref().map(|m| mib(m.total))),
            s("Consumo", SensorKind::Watts, d.power_usage().ok().map(|mw| mw as f32 / 1000.0)),
            s("Ventilador", SensorKind::Percent, d.fan_speed(0).ok().map(|v| v as f32)),
        ]
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        Some(&NVIDIA_APP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nvml_wrapper::error::NvmlError;

    #[test]
    fn nvml_missing_is_not_fatal() {
        assert!(NvidiaGpu::from_loader(|| Err(NvmlError::LibraryNotFound)).is_none());
        assert!(NvidiaGpu::from_loader(|| Err(NvmlError::DriverNotLoaded)).is_none());
    }
}
