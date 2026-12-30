//! Transporte HID intercambiable (real, en seco o falso para tests).

use hub_core::DeviceError;
use std::path::PathBuf;

/// Lo mínimo que hace falta para hablar con un aparato HID.
pub trait HidTransport: Send {
    /// Informe de salida (output report). Devuelve los bytes escritos.
    fn write(&mut self, data: &[u8]) -> Result<usize, DeviceError>;
    /// Informe de característica (feature report); `data[0]` es el id.
    fn send_feature(&mut self, data: &[u8]) -> Result<(), DeviceError>;
    /// Lee el informe de característica `report_id` de `len` bytes (id incluido).
    fn get_feature(&mut self, report_id: u8, len: usize) -> Result<Vec<u8>, DeviceError>;
    /// Lee un informe de entrada. `Ok(0)` si vence el plazo.
    fn read_timeout(&mut self, buf: &mut [u8], ms: i32) -> Result<usize, DeviceError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidInfo {
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub interface: i32,
    pub path: String,
}

impl HidInfo {
    /// `"VVVV:PPPP"` en hexadecimal, para registros.
    pub fn label(&self) -> String {
        format!("{:04X}:{:04X}", self.vid, self.pid)
    }
}

/// Todas las interfaces HID presentes. Lista vacía si no se puede enumerar.
pub fn enumerate_hid() -> Vec<HidInfo> {
    let Ok(api) = hidapi::HidApi::new() else { return vec![] };
    api.device_list()
        .map(|d| HidInfo {
            vid: d.vendor_id(),
            pid: d.product_id(),
            usage_page: d.usage_page(),
            usage: d.usage(),
            interface: d.interface_number(),
            path: d.path().to_string_lossy().into_owned(),
        })
        .collect()
}

/// Abre una interfaz. Con `dry_run`, las escrituras van al registro en seco
/// y las lecturas al aparato real (si se puede abrir).
pub fn open_hid(info: &HidInfo, dry_run: bool) -> Result<Box<dyn HidTransport>, DeviceError> {
    let real = open_real(info);
    if dry_run {
        let inner = real.ok().map(|r| Box::new(r) as Box<dyn HidTransport>);
        return Ok(Box::new(crate::dryrun::DryRunTransport::new(info.label(), dryrun_log_path(), inner)));
    }
    Ok(Box::new(real?))
}

/// `%APPDATA%\Nexo\dryrun.log`.
pub fn dryrun_log_path() -> PathBuf {
    data_dir().join("dryrun.log")
}

/// `%APPDATA%\Nexo`.
pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Nexo")
}

struct RealHid(hidapi::HidDevice);

fn open_real(info: &HidInfo) -> Result<RealHid, DeviceError> {
    let api = hidapi::HidApi::new().map_err(io)?;
    let path = std::ffi::CString::new(info.path.clone()).map_err(io)?;
    api.open_path(&path).map(RealHid).map_err(|_| DeviceError::Disconnected)
}

fn io(e: impl std::fmt::Display) -> DeviceError {
    DeviceError::Io(e.to_string())
}

impl HidTransport for RealHid {
    fn write(&mut self, data: &[u8]) -> Result<usize, DeviceError> {
        self.0.write(data).map_err(io)
    }
    fn send_feature(&mut self, data: &[u8]) -> Result<(), DeviceError> {
        self.0.send_feature_report(data).map_err(io)
    }
    fn get_feature(&mut self, report_id: u8, len: usize) -> Result<Vec<u8>, DeviceError> {
        let mut buf = vec![0u8; len];
        buf[0] = report_id;
        let n = self.0.get_feature_report(&mut buf).map_err(io)?;
        buf.truncate(n);
        Ok(buf)
    }
    fn read_timeout(&mut self, buf: &mut [u8], ms: i32) -> Result<usize, DeviceError> {
        self.0.read_timeout(buf, ms).map_err(io)
    }
}

/// Estado observable de un `FakeTransport`.
#[cfg(any(test, feature = "fake"))]
#[derive(Debug, Default)]
pub struct FakeState {
    pub written: Vec<Vec<u8>>,
    pub features_sent: Vec<Vec<u8>>,
    pub responses: std::collections::VecDeque<Vec<u8>>,
    pub feature_reports: std::collections::HashMap<u8, Vec<u8>>,
    pub fail_writes: bool,
}

/// Transporte falso para tests. Clonarlo comparte el mismo estado.
#[cfg(any(test, feature = "fake"))]
#[derive(Debug, Default, Clone)]
pub struct FakeTransport(std::sync::Arc<std::sync::Mutex<FakeState>>);

#[cfg(any(test, feature = "fake"))]
impl FakeTransport {
    pub fn handle(&self) -> std::sync::Arc<std::sync::Mutex<FakeState>> {
        self.0.clone()
    }
}

#[cfg(any(test, feature = "fake"))]
impl HidTransport for FakeTransport {
    fn write(&mut self, data: &[u8]) -> Result<usize, DeviceError> {
        let mut s = self.0.lock().unwrap();
        if s.fail_writes {
            return Err(DeviceError::Io("fallo simulado".into()));
        }
        s.written.push(data.to_vec());
        Ok(data.len())
    }
    fn send_feature(&mut self, data: &[u8]) -> Result<(), DeviceError> {
        let mut s = self.0.lock().unwrap();
        if s.fail_writes {
            return Err(DeviceError::Io("fallo simulado".into()));
        }
        s.features_sent.push(data.to_vec());
        Ok(())
    }
    fn get_feature(&mut self, report_id: u8, _len: usize) -> Result<Vec<u8>, DeviceError> {
        self.0.lock().unwrap().feature_reports.get(&report_id).cloned().ok_or(DeviceError::Disconnected)
    }
    fn read_timeout(&mut self, buf: &mut [u8], _ms: i32) -> Result<usize, DeviceError> {
        match self.0.lock().unwrap().responses.pop_front() {
            Some(r) => {
                let n = r.len().min(buf.len());
                buf[..n].copy_from_slice(&r[..n]);
                Ok(n)
            }
            None => Ok(0),
        }
    }
}
