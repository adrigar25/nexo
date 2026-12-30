//! Modo en seco: registra lo que se enviaría sin enviarlo.

use crate::transport::HidTransport;
use hub_core::DeviceError;
use std::io::Write;
use std::path::PathBuf;

/// Línea del registro en seco: `"<ts> <label> <tipo> <hex>"`.
pub fn hex_line(label: &str, kind: &str, data: &[u8]) -> String {
    let hex: Vec<String> = data.iter().map(|b| format!("{b:02X}")).collect();
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{ts} {label} {kind} {}", hex.join(" "))
}

/// Las escrituras se registran en `log` (`"<ts> <label> <tipo> <hex>"`) y no se envían;
/// las lecturas van al aparato real si existe.
pub struct DryRunTransport {
    label: String,
    log: PathBuf,
    inner: Option<Box<dyn HidTransport>>,
}

impl DryRunTransport {
    pub fn new(label: String, log: PathBuf, inner: Option<Box<dyn HidTransport>>) -> DryRunTransport {
        DryRunTransport { label, log, inner }
    }

    fn record(&self, kind: &str, data: &[u8]) -> Result<(), DeviceError> {
        if let Some(dir) = self.log.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .map_err(|e| DeviceError::Io(e.to_string()))?;
        writeln!(f, "{}", hex_line(&self.label, kind, data)).map_err(|e| DeviceError::Io(e.to_string()))
    }
}

impl HidTransport for DryRunTransport {
    fn write(&mut self, data: &[u8]) -> Result<usize, DeviceError> {
        self.record("output", data)?;
        Ok(data.len())
    }
    fn send_feature(&mut self, data: &[u8]) -> Result<(), DeviceError> {
        self.record("feature", data)
    }
    fn get_feature(&mut self, report_id: u8, len: usize) -> Result<Vec<u8>, DeviceError> {
        self.inner.as_mut().ok_or(DeviceError::Disconnected)?.get_feature(report_id, len)
    }
    fn read_timeout(&mut self, buf: &mut [u8], ms: i32) -> Result<usize, DeviceError> {
        self.inner.as_mut().ok_or(DeviceError::Disconnected)?.read_timeout(buf, ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{FakeTransport, HidTransport};

    #[test]
    fn writes_hex_line() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("dryrun.log");
        let fake = FakeTransport::default();
        let seen = fake.handle();
        let mut t = DryRunTransport::new("1462:7C56".into(), log.clone(), Some(Box::new(fake)));
        t.send_feature(&[0x52, 0x01]).unwrap();
        t.write(&[0x05, 0xFF]).unwrap();
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("1462:7C56 feature 52 01"), "{text}");
        assert!(text.contains("1462:7C56 output 05 FF"), "{text}");
        let s = seen.lock().unwrap();
        assert!(s.written.is_empty() && s.features_sent.is_empty());
    }

    #[test]
    fn reads_go_to_real_device() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakeTransport::default();
        fake.handle().lock().unwrap().feature_reports.insert(0x52, vec![0x52, 9]);
        let mut t = DryRunTransport::new("x".into(), dir.path().join("l"), Some(Box::new(fake)));
        assert_eq!(t.get_feature(0x52, 2).unwrap(), vec![0x52, 9]);
    }
}
