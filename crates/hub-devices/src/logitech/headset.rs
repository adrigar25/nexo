//! Cascos Logitech PRO X 2 (046D:0AF7). No hablan HID++: usan mensajes propios de 64 bytes por la
//! página FFA0. Aquí solo se pregunta la batería (lo mismo que hace G HUB); el resto queda en G HUB.
//! Formato tomado de HeadsetControl (`logitech_gpro_x2_lightspeed.hpp`).

use crate::apps::G_HUB;
use crate::transport::HidTransport;
use hub_core::battery::Charge;
use hub_core::{Device, DeviceId, DeviceStatus, OfficialApp, Sensor};
use std::time::{Duration, Instant};

/// La batería cambia despacio: se pregunta de vez en cuando.
const ASK_EVERY: Duration = Duration::from_secs(10);
const ASK: [u8; 10] = [0x51, 0x08, 0x00, 0x03, 0x1A, 0x00, 0x03, 0x00, 0x04, 0x0A];

#[derive(Debug, PartialEq)]
enum Reply {
    Battery(Charge),
    /// El receptor contesta, pero no tiene los cascos al otro lado.
    Off,
    Other,
}

fn parse(m: &[u8]) -> Reply {
    match m {
        // El receptor no puede pasar nuestra pregunta: no hay cascos encendidos.
        [0x51, _, _, 0xFF, 0x03, 0x1A, 0x0B, ..] => Reply::Off,
        // Aviso de conexión: el último byte dice si están.
        [0x51, 0x05, _, 0x03, 0x00, _, 0x00, ..] => Reply::Off,
        [0x51, 0x0B, _, _, _, _, _, _, 0x04, _, v @ 0..=100, _, state, ..] => Reply::Battery(Charge::new(*v, *state == 0x02)),
        _ => Reply::Other,
    }
}

pub struct LogiHeadset {
    dev: Option<Box<dyn HidTransport>>,
    status: DeviceStatus,
    battery: Option<Charge>,
    asked: Option<Instant>,
}

impl LogiHeadset {
    /// `transport` es la colección FFA0 de los cascos.
    pub fn new(transport: Option<Box<dyn HidTransport>>) -> LogiHeadset {
        LogiHeadset { dev: transport, status: DeviceStatus::Ok, battery: None, asked: None }
    }

    /// Recoge lo que haya llegado y, si toca, vuelve a preguntar. Nunca espera la respuesta: este hilo
    /// también mueve las luces y se notaría un salto.
    fn poll(&mut self) {
        let Some(dev) = self.dev.as_mut() else { return };
        let mut buf = [0u8; 64];
        for _ in 0..64 {
            let n = match dev.read_timeout(&mut buf, 0) {
                Ok(n) if n > 0 => n,
                _ => break,
            };
            match parse(&buf[..n]) {
                Reply::Battery(v) => (self.status, self.battery) = (DeviceStatus::Ok, Some(v)),
                Reply::Off => (self.status, self.battery) = (DeviceStatus::Disconnected, None),
                Reply::Other => {}
            }
        }
        if self.asked.is_none_or(|t| t.elapsed() >= ASK_EVERY) {
            self.asked = Some(Instant::now());
            let mut msg = [0u8; 64];
            msg[..ASK.len()].copy_from_slice(&ASK);
            if dev.write(&msg).is_err() {
                (self.status, self.battery) = (DeviceStatus::Disconnected, None);
            }
        }
    }
}

impl Device for LogiHeadset {
    fn id(&self) -> DeviceId {
        DeviceId("logi-headset".into())
    }
    fn name(&self) -> String {
        "Cascos Logitech".into()
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    fn sensors(&mut self) -> Vec<Sensor> {
        self.poll();
        Sensor::battery(self.battery)
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        Some(&G_HUB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::FakeTransport;

    const OFF: [u8; 8] = [0x51, 0x05, 0x00, 0xFF, 0x03, 0x1A, 0x0B, 0x00];

    fn battery(v: u8) -> Vec<u8> {
        vec![0x51, 0x0B, 0x00, 0x03, 0x10, 0x00, 0x05, 0x00, 0x04, 0x0A, v, 0x00, 0x00]
    }

    #[test]
    fn reads_the_battery_and_when_they_are_off() {
        assert_eq!(parse(&battery(94)), Reply::Battery(Charge::new(94, false)));
        let mut plugged = battery(94);
        plugged[12] = 0x02;
        assert_eq!(parse(&plugged), Reply::Battery(Charge::new(94, true)), "enchufados");
        assert_eq!(parse(&battery(140)), Reply::Other, "un porcentaje imposible se ignora");
        assert_eq!(parse(&OFF), Reply::Off, "respuesta real con los cascos apagados");
        assert_eq!(parse(&[0x51, 0x05, 0x00, 0x03, 0x00, 0x00, 0x00]), Reply::Off, "se acaban de apagar");
        assert_eq!(parse(&[0x51, 0x05, 0x00, 0x03, 0x00, 0x00, 0x01]), Reply::Other, "se acaban de encender");
        assert_eq!(parse(&[0x51, 0x03, 0x00, 0x03, 0x1A]), Reply::Other, "acuse de recibo");
        assert_eq!(parse(&[]), Reply::Other);
    }

    #[test]
    fn asks_now_and_picks_the_answer_up_later() {
        let f = FakeTransport::default();
        let mut h = LogiHeadset::new(Some(Box::new(f.clone())));
        assert_eq!(h.sensors()[0].value, None, "no se espera la respuesta");
        assert_eq!(f.handle().lock().unwrap().written.len(), 1);
        f.handle().lock().unwrap().responses.extend([vec![0x51, 0x03, 0x00, 0x03, 0x1A], battery(82)]);
        assert_eq!(h.sensors()[0].value, Some(82.0));
        assert_eq!(h.sensors()[0].value, Some(82.0), "se recuerda");
        assert_eq!(f.handle().lock().unwrap().written.len(), 1, "no se pregunta a cada rato");
        f.handle().lock().unwrap().responses.push_back(OFF.to_vec());
        assert_eq!(h.sensors()[0].value, None);
        assert_eq!(h.status(), DeviceStatus::Disconnected);
        f.handle().lock().unwrap().responses.push_back(battery(81));
        assert_eq!((h.sensors()[0].value, h.status()), (Some(81.0), DeviceStatus::Ok), "se vuelven a encender");
    }

    #[test]
    fn without_the_channel_there_is_no_battery() {
        let mut h = LogiHeadset::new(None);
        assert_eq!(h.sensors()[0].value, None);
        assert_eq!(h.official_app().unwrap().name, "Logitech G HUB");
    }
}
