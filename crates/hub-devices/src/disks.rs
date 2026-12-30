//! Discos: espacio por volumen y temperatura de su disco físico (sin administrador).

use hub_core::{Device, DeviceId, DeviceStatus, Sensor, SensorKind};
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceTemperatureProperty, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
    STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY,
};
use windows::Win32::System::IO::DeviceIoControl;

const DRIVE_FIXED: u32 = 3;

/// Lee `STORAGE_TEMPERATURE_DATA_DESCRIPTOR`: InfoCount en el byte 12, y la primera
/// `STORAGE_TEMPERATURE_INFO` empieza en el 24 con la temperatura (i16, °C) en su byte 2.
pub fn parse_temperature(b: &[u8]) -> Option<f32> {
    if b.len() < 28 {
        return None;
    }
    let count = u16::from_le_bytes([b[12], b[13]]);
    if count == 0 {
        return None;
    }
    let t = i16::from_le_bytes([b[26], b[27]]);
    (-40..=150).contains(&t).then_some(t as f32)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Abre un dispositivo con acceso 0 (solo consultas; no hace falta administrador).
fn open_query(path: &str) -> Option<HANDLE> {
    let w = wide(path);
    unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()
    }
}

fn physical_number(letter: char) -> Option<u32> {
    let h = open_query(&format!(r"\\.\{letter}:"))?;
    let mut num = STORAGE_DEVICE_NUMBER::default();
    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some(&mut num as *mut _ as *mut c_void),
            std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut ret),
            None,
        )
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    ok.ok().map(|_| num.DeviceNumber)
}

fn drive_temperature(n: u32) -> Option<f32> {
    let h = open_query(&format!(r"\\.\PhysicalDrive{n}"))?;
    let q = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceTemperatureProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut buf = [0u8; 512];
    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&q as *const _ as *const c_void),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(buf.as_mut_ptr() as *mut c_void),
            buf.len() as u32,
            Some(&mut ret),
            None,
        )
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    ok.ok()?;
    parse_temperature(&buf[..ret as usize])
}

pub struct Disk {
    letter: char,
    physical: Option<u32>,
    status: DeviceStatus,
}

impl Device for Disk {
    fn id(&self) -> DeviceId {
        DeviceId(format!("disk-{}", self.letter.to_ascii_lowercase()))
    }
    fn name(&self) -> String {
        format!("Disco {}:", self.letter)
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    fn sensors(&mut self) -> Vec<Sensor> {
        let root = wide(&format!("{}:\\", self.letter));
        let (mut free, mut total) = (0u64, 0u64);
        let ok = unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut free), Some(&mut total), None) }.is_ok();
        self.status = if ok { DeviceStatus::Ok } else { DeviceStatus::Disconnected };
        let gib = |b: u64| b as f32 / (1024.0 * 1024.0 * 1024.0);
        vec![
            Sensor { label: "Usado".into(), kind: SensorKind::GiB, value: ok.then(|| gib(total - free)) },
            Sensor { label: "Libre".into(), kind: SensorKind::GiB, value: ok.then(|| gib(free)) },
            Sensor { label: "Temperatura".into(), kind: SensorKind::TempC, value: self.physical.and_then(drive_temperature) },
        ]
    }
}

/// Un `Disk` por cada volumen fijo con letra.
pub fn detect_disks() -> Vec<Disk> {
    let mut buf = [0u16; 256];
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
        .split('\0')
        .filter(|r| !r.is_empty())
        .filter(|r| {
            let w = wide(r);
            let t = unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) };
            t == DRIVE_FIXED
        })
        .filter_map(|r| r.chars().next())
        .map(|letter| Disk { letter, physical: physical_number(letter), status: DeviceStatus::Ok })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_temperature_descriptor() {
        // STORAGE_TEMPERATURE_DATA_DESCRIPTOR con una entrada STORAGE_TEMPERATURE_INFO.
        let mut b = vec![0u8; 24 + 20];
        b[0..4].copy_from_slice(&1u32.to_le_bytes()); // Version
        b[4..8].copy_from_slice(&44u32.to_le_bytes()); // Size
        b[8..10].copy_from_slice(&84i16.to_le_bytes()); // CriticalTemperature
        b[12..14].copy_from_slice(&1u16.to_le_bytes()); // InfoCount
        b[26..28].copy_from_slice(&38i16.to_le_bytes()); // TemperatureInfo[0].Temperature
        assert_eq!(parse_temperature(&b), Some(38.0));
        b[12..14].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(parse_temperature(&b), None, "sin entradas");
        assert_eq!(parse_temperature(&b[..10]), None, "demasiado corto");
    }
}
