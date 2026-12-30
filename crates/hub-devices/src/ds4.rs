//! Mando DualShock 4 por USB (054C:09CC / 054C:05C4): barra de luz y batería.

use crate::transport::{open_hid, HidInfo, HidTransport};
use hub_core::battery::Charge;
use hub_core::{Device, DeviceError, DeviceId, DeviceStatus, Effect, Lighting, Sensor};

const OUTPUT_LEN: usize = 32;
const INPUT_REPORT: u8 = 0x01;
const BATTERY_BYTE: usize = 30;

pub struct Ds4 {
    transport: Box<dyn HidTransport>,
    status: DeviceStatus,
}

/// Byte 30 del informe 0x01: nivel en los 4 bits bajos; con cable (bit 4) llega a 11, sin cable a 10.
pub fn battery(b: u8) -> Charge {
    Charge::new(((b & 0x0F) as u16 * 10).min(100) as u8, b & 0x10 != 0)
}

impl Ds4 {
    pub fn new(transport: Box<dyn HidTransport>) -> Ds4 {
        Ds4 { transport, status: DeviceStatus::Ok }
    }

    fn track<T>(&mut self, r: Result<T, DeviceError>) -> Result<T, DeviceError> {
        match &r {
            Err(DeviceError::Disconnected) | Err(DeviceError::Io(_)) => self.status = DeviceStatus::Disconnected,
            Ok(_) => self.status = DeviceStatus::Ok,
            _ => {}
        }
        r
    }

    fn read_battery(&mut self) -> Result<Option<Charge>, DeviceError> {
        let mut buf = [0u8; 64];
        // El mando manda informes sin parar; se miran unos pocos hasta encontrar el 0x01.
        for _ in 0..8 {
            let n = self.transport.read_timeout(&mut buf, 100)?;
            if n == 0 {
                return Err(DeviceError::Disconnected);
            }
            if buf[0] == INPUT_REPORT && n > BATTERY_BYTE {
                return Ok(Some(battery(buf[BATTERY_BYTE])));
            }
        }
        Ok(None)
    }
}

impl Device for Ds4 {
    fn id(&self) -> DeviceId {
        DeviceId("ds4".into())
    }
    fn name(&self) -> String {
        "Mando PS4".into()
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    fn sensors(&mut self) -> Vec<Sensor> {
        let r = self.read_battery();
        Sensor::battery(self.track(r).ok().flatten())
    }
    fn lighting_effects(&self) -> &'static [Effect] {
        &[Effect::Static, Effect::Off]
    }
    fn fast_lighting(&self) -> bool {
        true
    }
    fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
        let l = l.clamped();
        let scale = |v: u8| (v as u16 * l.brightness as u16 / 100) as u8;
        let (r, g, b) = match l.effect {
            Effect::Off => (0, 0, 0),
            _ => (scale(l.color.r), scale(l.color.g), scale(l.color.b)),
        };
        let mut pkt = [0u8; OUTPUT_LEN];
        pkt[..9].copy_from_slice(&[0x05, 0xFF, 0x04, 0, 0, 0, r, g, b]);
        let res = self.transport.write(&pkt).map(|_| ());
        self.track(res)
    }
}

/// Mando por cable (la interfaz de mando, página 0x0001 uso 0x0005).
pub fn detect_ds4(infos: &[HidInfo], dry_run: bool) -> Option<Ds4> {
    let info = infos
        .iter()
        .find(|i| i.vid == 0x054C && matches!(i.pid, 0x09CC | 0x05C4) && i.usage_page == 0x0001 && i.usage == 0x0005)?;
    open_hid(info, dry_run).ok().map(Ds4::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::FakeTransport;
    use hub_core::{Device, DeviceStatus, Effect, Lighting, Rgb};

    fn ds4() -> (Ds4, FakeTransport) {
        let f = FakeTransport::default();
        (Ds4::new(Box::new(f.clone())), f)
    }

    #[test]
    fn lightbar_packet() {
        let (mut d, f) = ds4();
        d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0xFF, 0x6A, 0x1A), brightness: 100 }).unwrap();
        let w = f.handle().lock().unwrap().written[0].clone();
        assert_eq!(w.len(), 32);
        assert_eq!(&w[..9], &[0x05, 0xFF, 0x04, 0, 0, 0, 0xFF, 0x6A, 0x1A]);
        assert!(w[9..].iter().all(|b| *b == 0));
    }

    #[test]
    fn brightness_scales() {
        let (mut d, f) = ds4();
        d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0xFF, 0, 0), brightness: 50 }).unwrap();
        d.set_lighting(&Lighting { effect: Effect::Off, color: Rgb::new(0xFF, 0xFF, 0xFF), brightness: 100 }).unwrap();
        let h = f.handle();
        let s = h.lock().unwrap();
        assert_eq!(s.written[0][6], 0x7F);
        assert_eq!(&s.written[1][6..9], &[0, 0, 0]);
    }

    #[test]
    fn battery_parse() {
        assert_eq!(battery(0x1B), Charge::new(100, true));
        assert_eq!(battery(0x05), Charge::new(50, false));
        let (mut d, f) = ds4();
        let mut report = vec![0u8; 64];
        report[0] = 0x01;
        report[30] = 0x07;
        f.handle().lock().unwrap().responses.push_back(report);
        assert_eq!(d.sensors()[0].value, Some(70.0));
    }

    #[test]
    fn write_error_marks_disconnected() {
        let (mut d, f) = ds4();
        f.handle().lock().unwrap().fail_writes = true;
        assert!(d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0, 0, 0xFF), brightness: 100 }).is_err());
        assert_eq!(d.status(), DeviceStatus::Disconnected);
        assert_eq!(d.sensors()[0].value, None, "sin informes → sin dato");
    }
}
