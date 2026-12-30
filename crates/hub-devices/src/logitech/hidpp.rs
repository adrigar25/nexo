//! HID++ 2.0 con informes largos (0x11, 20 bytes).
//!
//! En Windows el receptor publica la colección corta (uso 0x0001) y la larga (uso 0x0002)
//! como dispositivos separados; usamos solo la larga, que los aparatos HID++ 2.0 aceptan
//! para cualquier petición.

use crate::transport::HidTransport;
use hub_core::DeviceError;
use std::time::{Duration, Instant};

pub const LONG_REPORT: u8 = 0x11;
pub const LONG_LEN: usize = 20;
pub const SW_ID: u8 = 0x0A;
/// Con este preguntan las versiones: así sus respuestas no se confunden con las de la batería o el DPI.
pub const VERSIONS_SW_ID: u8 = 0x0E;
const TIMEOUT: Duration = Duration::from_millis(1000);
const SLICE_MS: i32 = 20;

pub struct HidppDevice {
    transport: Box<dyn HidTransport>,
    /// Colección corta (uso 0x0001): por ahí llegan los errores del receptor.
    short: Option<Box<dyn HidTransport>>,
    index: u8,
    /// Software id de las peticiones; cambia tras un plazo vencido para no aceptar respuestas tardías.
    sw: u8,
    timeout: Duration,
}

impl HidppDevice {
    pub fn new(transport: Box<dyn HidTransport>, index: u8) -> HidppDevice {
        HidppDevice { transport, short: None, index, sw: SW_ID, timeout: TIMEOUT }
    }

    pub fn with_short_reader(mut self, short: Box<dyn HidTransport>) -> HidppDevice {
        self.short = Some(short);
        self
    }

    pub fn with_sw_id(mut self, sw: u8) -> HidppDevice {
        self.sw = sw;
        self
    }

    /// Cambia cuánto se espera cada respuesta; devuelve lo que había.
    pub fn set_timeout(&mut self, timeout: Duration) -> Duration {
        std::mem::replace(&mut self.timeout, timeout)
    }

    /// Mira, casi sin esperar, si el aparato ha dicho algo; si no, le llama para la próxima vez.
    pub fn awake(&mut self) -> bool {
        let mut buf = [0u8; 64];
        for t in [Some(&mut self.transport), self.short.as_mut()].into_iter().flatten() {
            for _ in 0..32 {
                let Ok(n) = t.read_timeout(&mut buf, 1) else { break };
                if n == 0 {
                    break;
                }
                if n > 2 && buf[1] == self.index && buf[2] != 0x8F {
                    return true;
                }
            }
        }
        let mut ping = vec![LONG_REPORT, self.index, 0x00, 0x10 | self.sw];
        ping.resize(LONG_LEN, 0);
        let _ = self.transport.write(&ping);
        false
    }

    /// Índice de una función HID++ (`None` si el aparato no la tiene).
    pub fn feature_index(&mut self, feature: u16) -> Result<Option<u8>, DeviceError> {
        let p = self.call(0x00, 0, &feature.to_be_bytes())?;
        Ok(if p[0] == 0 { None } else { Some(p[0]) })
    }

    /// Envía una petición y devuelve los 16 bytes de parámetros de la respuesta.
    pub fn call(&mut self, feat_idx: u8, function: u8, params: &[u8]) -> Result<Vec<u8>, DeviceError> {
        let r = self.call_once(feat_idx, function, params);
        if r == Err(DeviceError::Disconnected) {
            self.sw = match self.sw + 1 {
                VERSIONS_SW_ID.. => 0x01,
                n => n,
            };
        }
        r
    }

    fn call_once(&mut self, feat_idx: u8, function: u8, params: &[u8]) -> Result<Vec<u8>, DeviceError> {
        let fn_byte = (function << 4) | self.sw;
        let mut frame = vec![LONG_REPORT, self.index, feat_idx, fn_byte];
        frame.extend_from_slice(&params[..params.len().min(LONG_LEN - 4)]);
        frame.resize(LONG_LEN, 0);
        self.transport.write(&frame)?;

        let deadline = Instant::now() + self.timeout;
        let mut buf = [0u8; 64];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(DeviceError::Disconnected);
            }
            // Con dos colecciones se escuchan por turnos en ratos cortos.
            let mut got = None;
            if self.short.is_some() {
                for t in [&mut self.transport, self.short.as_mut().unwrap()] {
                    let n = t.read_timeout(&mut buf, SLICE_MS)?;
                    if n > 0 {
                        got = Some(n);
                        break;
                    }
                }
            } else {
                let n = self.transport.read_timeout(&mut buf, left.as_millis() as i32)?;
                if n == 0 {
                    return Err(DeviceError::Disconnected);
                }
                got = Some(n);
            }
            let Some(n) = got else { continue };
            if let Some(r) = self.matches(&buf[..n], feat_idx, fn_byte) {
                return r;
            }
        }
    }

    fn matches(&self, r: &[u8], feat_idx: u8, fn_byte: u8) -> Option<Result<Vec<u8>, DeviceError>> {
        if r.len() < 6 || r[1] != self.index {
            return None;
        }
        if (r[2] == 0xFF || r[2] == 0x8F) && r[3] == feat_idx && r[4] == fn_byte {
            // HID++ 1.0: 0x04 sin conexión, 0x08 aparato desconocido, 0x09 sin recursos = no está.
            let gone = r[2] == 0x8F && matches!(r[5], 0x04 | 0x08 | 0x09);
            return Some(Err(if gone { DeviceError::Disconnected } else { DeviceError::Unsupported }));
        }
        if r[0] == LONG_REPORT && r.len() >= LONG_LEN && r[2] == feat_idx && r[3] == fn_byte {
            return Some(Ok(r[4..LONG_LEN].to_vec()));
        }
        None
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::transport::FakeTransport;
    use hub_core::DeviceError;

    /// Respuesta larga de HID++ 2.0 con los parámetros dados.
    pub(crate) fn resp(index: u8, feat: u8, func: u8, params: &[u8]) -> Vec<u8> {
        let mut r = vec![0x11, index, feat, (func << 4) | SW_ID];
        r.extend_from_slice(params);
        r.resize(20, 0);
        r
    }

    #[test]
    fn late_answer_after_timeout_is_ignored() {
        let fake = FakeTransport::default();
        let mut d = HidppDevice::new(Box::new(fake.clone()), 0x01);
        assert_eq!(d.feature_index(0x0005), Err(DeviceError::Disconnected));
        {
            let h = fake.handle();
            let mut s = h.lock().unwrap();
            let mut late = resp(0x01, 0x00, 0, &[0x03]); // respuesta tardía a 0x0005
            late[3] = 0x0A;
            let mut real = resp(0x01, 0x00, 0, &[0x06]);
            real[3] = 0x0B;
            s.responses.push_back(late);
            s.responses.push_back(real);
        }
        assert_eq!(d.feature_index(0x1004).unwrap(), Some(6));
        assert_eq!(fake.handle().lock().unwrap().written[1][3], 0x0B);
    }

    #[test]
    fn builds_getfeature_frame() {
        let fake = FakeTransport::default();
        fake.handle().lock().unwrap().responses.push_back(resp(0x01, 0x00, 0, &[0x05]));
        let mut d = HidppDevice::new(Box::new(fake.clone()), 0x01);
        d.feature_index(0x1004).unwrap();
        let w = fake.handle().lock().unwrap().written[0].clone();
        assert_eq!(&w[..7], &[0x11, 0x01, 0x00, 0x0A, 0x10, 0x04, 0x00]);
        assert_eq!(w.len(), 20);
    }

    #[test]
    fn parses_feature_index() {
        let fake = FakeTransport::default();
        fake.handle().lock().unwrap().responses.push_back(resp(0x01, 0x00, 0, &[0x05]));
        let mut d = HidppDevice::new(Box::new(fake), 0x01);
        assert_eq!(d.feature_index(0x1004).unwrap(), Some(5));
    }

    #[test]
    fn missing_feature_is_none() {
        let fake = FakeTransport::default();
        fake.handle().lock().unwrap().responses.push_back(resp(0x01, 0x00, 0, &[0x00]));
        let mut d = HidppDevice::new(Box::new(fake), 0x01);
        assert_eq!(d.feature_index(0x1004).unwrap(), None);
    }

    #[test]
    fn ignores_unrelated_reports() {
        let fake = FakeTransport::default();
        {
            let h = fake.handle();
            let mut s = h.lock().unwrap();
            s.responses.push_back(resp(0x02, 0x04, 0, &[0x99]));
            s.responses.push_back(resp(0x01, 0x00, 0, &[0x07]));
        }
        let mut d = HidppDevice::new(Box::new(fake), 0x01);
        assert_eq!(d.feature_index(0x2201).unwrap(), Some(7));
    }

    #[test]
    fn hidpp_error_is_unsupported() {
        let fake = FakeTransport::default();
        fake.handle().lock().unwrap().responses.push_back(vec![0x11, 0x01, 0xFF, 0x05, 0x1A, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut d = HidppDevice::new(Box::new(fake), 0x01);
        assert_eq!(d.call(0x05, 1, &[]), Err(DeviceError::Unsupported));
    }

    #[test]
    fn receiver_error_on_short_collection_is_disconnected() {
        let long = FakeTransport::default();
        let short = FakeTransport::default();
        short.handle().lock().unwrap().responses.push_back(vec![0x10, 0x01, 0x8F, 0x00, 0x0A, 0x08, 0x00]);
        let mut d = HidppDevice::new(Box::new(long.clone()), 0x01).with_short_reader(Box::new(short));
        assert_eq!(d.feature_index(0x1004), Err(DeviceError::Disconnected));
        assert_eq!(long.handle().lock().unwrap().written.len(), 1, "se escribe por la colección larga");
    }

    #[test]
    fn long_answer_still_read_with_short_reader() {
        let long = FakeTransport::default();
        long.handle().lock().unwrap().responses.push_back(resp(0x01, 0x00, 0, &[0x05]));
        let mut d = HidppDevice::new(Box::new(long), 0x01).with_short_reader(Box::new(FakeTransport::default()));
        assert_eq!(d.feature_index(0x1004).unwrap(), Some(5));
    }

    #[test]
    fn timeout_is_disconnected() {
        let mut d = HidppDevice::new(Box::new(FakeTransport::default()), 0x01);
        assert_eq!(d.call(0x05, 1, &[]), Err(DeviceError::Disconnected));
    }
}
