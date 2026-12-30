//! Luces de la Gigabyte RTX 4070 GAMING OC (RGB Fusion 2 por I2C). Ver docs/protocolos/gigabyte-gpu.md.

use crate::apps::GIGABYTE_CC;
use crate::conflict::{blocking_app, ProcessList, SystemProcesses};
use crate::nvapi_i2c::{DryRunI2c, I2cBus, NvApiI2c, PciIds};
use hub_core::{Device, DeviceError, DeviceId, DeviceStatus, Effect, Lighting, OfficialApp};

pub const ADDR: u8 = 0x71;
/// Única tarjeta admitida: NVIDIA RTX 4070 (10DE:2786) de Gigabyte GAMING OC (1458:40C6).
pub const SUPPORTED: PciIds = (0x10DE, 0x2786, 0x1458, 0x40C6);
const ZONES: u8 = 5;
const MODE_STATIC: u8 = 0x01;
const MODE_BREATHING: u8 = 0x02;
const MODE_COLOR_CYCLE: u8 = 0x03;
const SPEED_NORMAL: u8 = 0x02;
const BRIGHTNESS_MAX: u8 = 0x63;

pub struct GigabyteGpuRgb {
    bus: Box<dyn I2cBus>,
    procs: Box<dyn ProcessList + Send>,
    status: DeviceStatus,
    /// Firma de detección ya comprobada.
    verified: bool,
}

/// Firma de OpenRGB: empieza por 0xAB y no es el eco `AB AB AB AB` de un bus DDC.
fn signature_ok(r: &[u8]) -> bool {
    r.len() == 4 && r[0] == 0xAB && !(r[1] == 0xAB && r[2] == 0xAB && r[3] == 0xAB)
}

/// Paquetes de 8 bytes para todas las zonas (sin guardar en la tarjeta).
fn packets(l: &Lighting) -> Vec<[u8; 8]> {
    let l = l.clamped();
    let (mode, (r, g, b), mut bright) = match l.effect.native() {
        Effect::Static => (MODE_STATIC, (l.color.r, l.color.g, l.color.b), l.brightness),
        Effect::Breathing => (MODE_BREATHING, (l.color.r, l.color.g, l.color.b), l.brightness),
        Effect::Off => (MODE_STATIC, (0, 0, 0), 0),
        _ => (MODE_COLOR_CYCLE, (0, 0, 0), l.brightness),
    };
    bright = ((bright as u16 * BRIGHTNESS_MAX as u16 + 50) / 100) as u8;
    if mode == MODE_BREATHING {
        bright = BRIGHTNESS_MAX;
    }
    let mut out = Vec::new();
    for z in 0..ZONES {
        out.push([0x88, mode, SPEED_NORMAL, bright, 0x00, z + 1, 0x00, 0x00]);
        if mode == MODE_COLOR_CYCLE {
            continue;
        }
        out.push(match z {
            0 | 1 => [0xB0, mode, r, g, b, r, g, b],
            2 => [0xB1, mode, r, g, b, 0, 0, 0],
            _ => [0x40, r, g, b, z + 1, 0, 0, 0],
        });
    }
    out
}

impl GigabyteGpuRgb {
    /// Hace la sonda de detección de OpenRGB; `None` si la respuesta no es la esperada.
    pub fn verify(bus: Box<dyn I2cBus>, procs: Box<dyn ProcessList + Send>) -> Option<GigabyteGpuRgb> {
        let mut d = GigabyteGpuRgb { bus, procs, status: DeviceStatus::Ok, verified: false };
        d.probe().ok()?;
        Some(d)
    }

    /// Sin sondear todavía (la app oficial está abierta): se sondea antes de la primera escritura.
    pub fn pending(bus: Box<dyn I2cBus>, procs: Box<dyn ProcessList + Send>) -> GigabyteGpuRgb {
        let status = match blocking_app(&GIGABYTE_CC, procs.as_ref()) {
            Some(app) => DeviceStatus::Blocked(app),
            None => DeviceStatus::Ok,
        };
        GigabyteGpuRgb { bus, procs, status, verified: false }
    }

    fn probe(&mut self) -> Result<(), DeviceError> {
        self.bus.write(ADDR, &[0xAB, 0, 0, 0, 0, 0, 0, 0])?;
        let r = self.bus.read(ADDR, 4)?;
        if !signature_ok(&r) {
            return Err(DeviceError::UnexpectedResponse(format!("firma de luces {r:02X?}, se esperaba AB …")));
        }
        self.verified = true;
        Ok(())
    }
}

impl Device for GigabyteGpuRgb {
    fn id(&self) -> DeviceId {
        DeviceId("gpu-gigabyte-rgb".into())
    }
    fn name(&self) -> String {
        "Luces de la gráfica".into()
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    fn lighting_effects(&self) -> &'static [Effect] {
        &[Effect::Static, Effect::Breathing, Effect::ColorCycle, Effect::Off]
    }
    fn fast_lighting(&self) -> bool {
        true
    }
    fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
        if let Some(app) = blocking_app(&GIGABYTE_CC, self.procs.as_ref()) {
            self.status = DeviceStatus::Blocked(app);
            return Err(DeviceError::OfficialAppRunning(app));
        }
        if !self.verified {
            self.probe()?;
        }
        for p in packets(l) {
            if let Err(e) = self.bus.write(ADDR, &p) {
                self.status = DeviceStatus::Disconnected;
                return Err(e);
            }
        }
        self.status = DeviceStatus::Ok;
        Ok(())
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        Some(&GIGABYTE_CC)
    }
}

/// Solo para la tarjeta exacta de SUPPORTED. Con Gigabyte Control Center abierto no se sondea:
/// la tarjeta aparece bloqueada y se sondea antes de la primera escritura.
/// En seco no se toca el bus: se registran las escrituras y la sonda se da por buena.
pub fn detect_gigabyte_gpu(dry_run: bool) -> Option<GigabyteGpuRgb> {
    let (bus, ids) = NvApiI2c::open()?;
    if ids != SUPPORTED {
        return None;
    }
    let bus: Box<dyn I2cBus> = if dry_run {
        Box::new(DryRunI2c { label: "gpu-gigabyte".into(), log: crate::transport::dryrun_log_path(), probe_answer: vec![0xAB, 0x10, 0x52, 0x07] })
    } else {
        Box::new(bus)
    };
    if blocking_app(&GIGABYTE_CC, &SystemProcesses).is_some() {
        return Some(GigabyteGpuRgb::pending(bus, Box::new(SystemProcesses)));
    }
    GigabyteGpuRgb::verify(bus, Box::new(SystemProcesses))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conflict::ProcessList;
    use crate::nvapi_i2c::FakeI2c;
    use hub_core::{Device, DeviceError, DeviceStatus, Effect, Lighting, Rgb};

    struct Procs(Vec<&'static str>);
    impl ProcessList for Procs {
        fn running(&self) -> Vec<String> {
            self.0.iter().map(|s| s.to_string()).collect()
        }
    }

    const PROBE: [u8; 8] = [0xAB, 0, 0, 0, 0, 0, 0, 0];

    fn gpu(answer: [u8; 4], procs: Vec<&'static str>) -> (Option<GigabyteGpuRgb>, FakeI2c) {
        let bus = FakeI2c::default();
        bus.state().lock().unwrap().reads.push_back(answer.to_vec());
        (GigabyteGpuRgb::verify(Box::new(bus.clone()), Box::new(Procs(procs))), bus)
    }

    #[test]
    fn refuses_unknown_signature() {
        for bad in [[0x00, 0, 0, 0], [0xAB, 0xAB, 0xAB, 0xAB], [0x12, 0x11, 0x52, 0x03]] {
            let (d, bus) = gpu(bad, vec![]);
            assert!(d.is_none(), "{bad:02X?}");
            let w = bus.state().lock().unwrap().writes.clone();
            assert_eq!(w, vec![(0x71, PROBE.to_vec())], "solo la sonda de detección");
        }
    }

    #[test]
    fn static_color_command() {
        let (d, bus) = gpu([0xAB, 0x10, 0x52, 0x07], vec![]);
        let mut d = d.expect("firma válida");
        d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0, 0xFF, 0), brightness: 100 }).unwrap();
        let w: Vec<Vec<u8>> = bus.state().lock().unwrap().writes.iter().skip(1).map(|(a, b)| {
            assert_eq!(*a, 0x71);
            b.clone()
        }).collect();
        let expected: Vec<Vec<u8>> = vec![
            vec![0x88, 0x01, 0x02, 0x63, 0x00, 0x01, 0x00, 0x00],
            vec![0xB0, 0x01, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00],
            vec![0x88, 0x01, 0x02, 0x63, 0x00, 0x02, 0x00, 0x00],
            vec![0xB0, 0x01, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00],
            vec![0x88, 0x01, 0x02, 0x63, 0x00, 0x03, 0x00, 0x00],
            vec![0xB1, 0x01, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00],
            vec![0x88, 0x01, 0x02, 0x63, 0x00, 0x04, 0x00, 0x00],
            vec![0x40, 0x00, 0xFF, 0x00, 0x04, 0x00, 0x00, 0x00],
            vec![0x88, 0x01, 0x02, 0x63, 0x00, 0x05, 0x00, 0x00],
            vec![0x40, 0x00, 0xFF, 0x00, 0x05, 0x00, 0x00, 0x00],
        ];
        assert_eq!(w, expected);
        assert!(!w.iter().any(|p| p[0] == 0xAA), "nunca guardar en la tarjeta");
    }

    #[test]
    fn breathing_forces_max_and_cycle_sends_only_mode() {
        let (d, bus) = gpu([0xAB, 0x10, 0x52, 0x07], vec![]);
        let mut d = d.unwrap();
        d.set_lighting(&Lighting { effect: Effect::Breathing, color: Rgb::new(1, 2, 3), brightness: 10 }).unwrap();
        d.set_lighting(&Lighting { effect: Effect::ColorCycle, color: Rgb::new(1, 2, 3), brightness: 50 }).unwrap();
        let w = bus.state().lock().unwrap().writes.clone();
        assert_eq!(w[1].1, vec![0x88, 0x02, 0x02, 0x63, 0x00, 0x01, 0x00, 0x00]);
        let cycle: Vec<_> = w.iter().skip(11).map(|(_, b)| b.clone()).collect();
        assert_eq!(cycle.len(), 5);
        assert_eq!(cycle[0], vec![0x88, 0x03, 0x02, 0x32, 0x00, 0x01, 0x00, 0x00]);
    }

    struct SharedProcs(std::sync::Arc<std::sync::Mutex<Vec<String>>>);
    impl ProcessList for SharedProcs {
        fn running(&self) -> Vec<String> {
            self.0.lock().unwrap().clone()
        }
    }

    #[test]
    fn shown_blocked_while_gcc_open_then_probes_before_first_write() {
        let procs = std::sync::Arc::new(std::sync::Mutex::new(vec!["GCC.exe".to_string()]));
        let bus = FakeI2c::default();
        let mut d = GigabyteGpuRgb::pending(Box::new(bus.clone()), Box::new(SharedProcs(procs.clone())));
        assert!(matches!(d.status(), DeviceStatus::Blocked(_)));
        assert!(bus.state().lock().unwrap().writes.is_empty(), "sin sondear con GCC abierto");
        procs.lock().unwrap().clear();
        bus.state().lock().unwrap().reads.push_back(vec![0x00, 0, 0, 0]);
        let l = Lighting { effect: Effect::Static, color: Rgb::new(0, 0xFF, 0), brightness: 100 };
        assert!(matches!(d.set_lighting(&l), Err(DeviceError::UnexpectedResponse(_))));
        assert_eq!(bus.state().lock().unwrap().writes, vec![(0x71, PROBE.to_vec())], "firma mala: solo la sonda");
        bus.state().lock().unwrap().reads.push_back(vec![0xAB, 0x10, 0x52, 0x07]);
        d.set_lighting(&l).unwrap();
        assert_eq!(bus.state().lock().unwrap().writes.len(), 1 + 1 + 10);
    }

    #[test]
    fn blocked_when_gigabyte_cc_running() {
        let (d, bus) = gpu([0xAB, 0x10, 0x52, 0x07], vec!["GCC.exe"]);
        let mut d = d.expect("se detecta igualmente");
        let before = bus.state().lock().unwrap().writes.len();
        let r = d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0, 0, 0), brightness: 0 });
        assert!(matches!(r, Err(DeviceError::OfficialAppRunning(_))));
        assert_eq!(bus.state().lock().unwrap().writes.len(), before);
        assert!(matches!(d.status(), DeviceStatus::Blocked(_)));
    }
}
