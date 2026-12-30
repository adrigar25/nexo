//! Bus I2C de la GPU NVIDIA a través de NVAPI (`nvapi64.dll`). Ver docs/protocolos/gigabyte-gpu.md.

use crate::dryrun::hex_line;
use hub_core::DeviceError;
use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;

pub trait I2cBus: Send {
    fn write(&mut self, addr: u8, data: &[u8]) -> Result<(), DeviceError>;
    fn read(&mut self, addr: u8, len: usize) -> Result<Vec<u8>, DeviceError>;
}

/// `NV_I2C_INFO_V3` de OpenRGB `dependencies/NVFC/nvapi.h` (x64: 64 bytes).
#[repr(C)]
pub struct NvI2cInfoV3 {
    pub version: u32,
    pub display_mask: u32,
    pub is_ddc_port: u8,
    pub i2c_dev_address: u8,
    pub i2c_reg_address: *mut u8,
    pub reg_addr_size: u32,
    pub data: *mut u8,
    pub size: u32,
    pub i2c_speed: u32,
    pub i2c_speed_khz: u32,
    pub port_id: u8,
    pub is_port_id_set: u32,
}

impl NvI2cInfoV3 {
    /// Igual que `i2c_smbus_nvapi::i2c_xfer`: puerto 1, sin registro, velocidad por defecto.
    pub fn new(addr: u8, data: *mut u8, size: u32) -> NvI2cInfoV3 {
        NvI2cInfoV3 {
            version: (3 << 16) | std::mem::size_of::<NvI2cInfoV3>() as u32,
            display_mask: 0,
            is_ddc_port: 0,
            i2c_dev_address: addr << 1,
            i2c_reg_address: std::ptr::null_mut(),
            reg_addr_size: 0,
            data,
            size,
            i2c_speed: 0xFFFF,
            i2c_speed_khz: 0,
            port_id: 1,
            is_port_id_set: 1,
        }
    }
}

type QueryInterface = unsafe extern "C" fn(u32) -> *mut c_void;
type Initialize = unsafe extern "C" fn() -> i32;
type EnumPhysicalGpus = unsafe extern "C" fn(*mut *mut c_void, *mut i32) -> i32;
type GetPciIdentifiers = unsafe extern "C" fn(*mut c_void, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
type I2cEx = unsafe extern "C" fn(*mut c_void, *mut NvI2cInfoV3, *mut u32) -> i32;

/// Identificadores PCI de una GPU: (vendor, device, subvendor, subdevice).
pub type PciIds = (u16, u16, u16, u16);

pub struct NvApiI2c {
    _lib: libloading::Library,
    gpu: *mut c_void,
    write_ex: I2cEx,
    read_ex: I2cEx,
}

// El manejador de GPU de NVAPI es un puntero opaco válido mientras la DLL esté cargada.
unsafe impl Send for NvApiI2c {}

impl NvApiI2c {
    /// Abre la primera GPU física y devuelve el bus junto con sus identificadores PCI.
    pub fn open() -> Option<(NvApiI2c, PciIds)> {
        unsafe {
            let lib = libloading::Library::new("nvapi64.dll").ok()?;
            let qi: QueryInterface = *lib.get::<QueryInterface>(b"nvapi_QueryInterface\0").ok()?;
            let get = |id: u32| {
                let p = qi(id);
                (!p.is_null()).then_some(p)
            };
            let init: Initialize = std::mem::transmute(get(0x0150_E828)?);
            let enum_gpus: EnumPhysicalGpus = std::mem::transmute(get(0xE5AC_921F)?);
            let pci: GetPciIdentifiers = std::mem::transmute(get(0x2DDF_B66E)?);
            let write_ex: I2cEx = std::mem::transmute(get(0x283A_C65A)?);
            let read_ex: I2cEx = std::mem::transmute(get(0x4D7B_0709)?);
            if init() != 0 {
                return None;
            }
            let mut handles = [std::ptr::null_mut::<c_void>(); 64];
            let mut count = 0i32;
            if enum_gpus(handles.as_mut_ptr(), &mut count) != 0 || count < 1 {
                return None;
            }
            let gpu = handles[0];
            let (mut dev, mut sub, mut rev, mut ext) = (0u32, 0u32, 0u32, 0u32);
            if pci(gpu, &mut dev, &mut sub, &mut rev, &mut ext) != 0 {
                return None;
            }
            let ids = ((dev & 0xFFFF) as u16, (dev >> 16) as u16, (sub & 0xFFFF) as u16, (sub >> 16) as u16);
            Some((NvApiI2c { _lib: lib, gpu, write_ex, read_ex }, ids))
        }
    }
}

impl I2cBus for NvApiI2c {
    fn write(&mut self, addr: u8, data: &[u8]) -> Result<(), DeviceError> {
        let mut buf = data.to_vec();
        let mut info = NvI2cInfoV3::new(addr, buf.as_mut_ptr(), buf.len() as u32);
        let mut unknown = 0u32;
        match unsafe { (self.write_ex)(self.gpu, &mut info, &mut unknown) } {
            0 => Ok(()),
            e => Err(DeviceError::Io(format!("NvAPI_I2CWriteEx devolvió {e}"))),
        }
    }
    fn read(&mut self, addr: u8, len: usize) -> Result<Vec<u8>, DeviceError> {
        let mut buf = vec![0u8; len];
        let mut info = NvI2cInfoV3::new(addr, buf.as_mut_ptr(), len as u32);
        let mut unknown = 0u32;
        match unsafe { (self.read_ex)(self.gpu, &mut info, &mut unknown) } {
            0 => {
                buf.truncate((info.size as usize).min(len));
                Ok(buf)
            }
            e => Err(DeviceError::Io(format!("NvAPI_I2CReadEx devolvió {e}"))),
        }
    }
}

/// Modo en seco: apunta las escrituras en el registro y no toca el bus.
pub struct DryRunI2c {
    pub label: String,
    pub log: PathBuf,
    /// Lo que se devuelve a la sonda de detección (no se lee el bus real).
    pub probe_answer: Vec<u8>,
}

impl I2cBus for DryRunI2c {
    fn write(&mut self, addr: u8, data: &[u8]) -> Result<(), DeviceError> {
        if let Some(dir) = self.log.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&self.log).map_err(|e| DeviceError::Io(e.to_string()))?;
        writeln!(f, "{}", hex_line(&format!("{} i2c {addr:#04x}", self.label), "write", data)).map_err(|e| DeviceError::Io(e.to_string()))
    }
    fn read(&mut self, _addr: u8, len: usize) -> Result<Vec<u8>, DeviceError> {
        let mut r = self.probe_answer.clone();
        r.resize(len, 0);
        Ok(r)
    }
}

#[cfg(any(test, feature = "fake"))]
#[derive(Debug, Default)]
pub struct FakeI2cState {
    pub writes: Vec<(u8, Vec<u8>)>,
    pub reads: std::collections::VecDeque<Vec<u8>>,
}

#[cfg(any(test, feature = "fake"))]
#[derive(Clone, Default)]
pub struct FakeI2c(std::sync::Arc<std::sync::Mutex<FakeI2cState>>);

#[cfg(any(test, feature = "fake"))]
impl FakeI2c {
    pub fn state(&self) -> std::sync::Arc<std::sync::Mutex<FakeI2cState>> {
        self.0.clone()
    }
}

#[cfg(any(test, feature = "fake"))]
impl I2cBus for FakeI2c {
    fn write(&mut self, addr: u8, data: &[u8]) -> Result<(), DeviceError> {
        self.0.lock().unwrap().writes.push((addr, data.to_vec()));
        Ok(())
    }
    fn read(&mut self, _addr: u8, len: usize) -> Result<Vec<u8>, DeviceError> {
        let mut r = self.0.lock().unwrap().reads.pop_front().unwrap_or_default();
        r.truncate(len);
        Ok(r)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn i2c_info_layout_matches_nvapi() {
        assert_eq!(std::mem::size_of::<NvI2cInfoV3>(), 64);
        let i = NvI2cInfoV3::new(0x71, std::ptr::null_mut(), 8);
        assert_eq!(i.version, (3 << 16) | 64);
        assert_eq!(i.i2c_dev_address, 0xE2);
        assert_eq!((i.port_id, i.is_port_id_set, i.is_ddc_port, i.i2c_speed), (1, 1, 0, 0xFFFF));
    }
}
