//! Lo que todo aparato sabe hacer, y sus tipos.

use crate::{Effect, Lighting};
use serde::{Deserialize, Serialize};

/// Identificador estable de un aparato: `gpu-nvidia-0`, `cpu`, `disk-<n>`,
/// `msi-mystic-7c56`, `gpu-gigabyte-rgb`, `logi-mouse`, `logi-headset`, `ds4`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorKind {
    TempC,
    Percent,
    Mhz,
    Rpm,
    Watts,
    MiB,
    GiB,
    /// Sí (1) o no (0).
    Flag,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    pub label: String,
    pub kind: SensorKind,
    /// `None` = no se ha podido leer.
    pub value: Option<f32>,
}

impl Sensor {
    /// Los dos datos de una batería: el porcentaje y si está cargando.
    pub fn battery(charge: Option<crate::battery::Charge>) -> Vec<Sensor> {
        vec![
            Sensor { label: crate::battery::LEVEL.into(), kind: SensorKind::Percent, value: charge.map(|c| c.pct as f32) },
            Sensor { label: crate::battery::CHARGING.into(), kind: SensorKind::Flag, value: charge.map(|c| c.charging as u8 as f32) },
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SettingValue {
    Int(i64),
    Choice(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingOptions {
    Range { min: i64, max: i64, step: i64 },
    Choices(Vec<String>),
    /// Un color; el valor es `Choice("#RRGGBB")`.
    Color,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub value: SettingValue,
    pub options: SettingOptions,
}

/// App oficial de una marca: cómo reconocer que está abierta y cómo abrirla.
#[derive(Debug, PartialEq, Eq)]
pub struct OfficialApp {
    pub name: &'static str,
    pub process_names: &'static [&'static str],
    pub launch: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeviceError {
    #[error("este aparato no permite esto")]
    Unsupported,
    #[error("desconectado")]
    Disconnected,
    #[error("cierra {0} para controlar esto desde aquí")]
    OfficialAppRunning(&'static str),
    #[error("error de comunicación: {0}")]
    Io(String),
    #[error("respuesta inesperada del aparato: {0}")]
    UnexpectedResponse(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceStatus {
    Ok,
    Disconnected,
    /// La app oficial indicada está abierta: no se le envía nada.
    Blocked(&'static str),
}

/// Un aparato del PC. Solo `id`, `name` y `status` son obligatorios;
/// lo demás devuelve "no soportado" por defecto.
pub trait Device: Send {
    fn id(&self) -> DeviceId;
    fn name(&self) -> String;
    fn status(&self) -> DeviceStatus;
    fn sensors(&mut self) -> Vec<Sensor> {
        vec![]
    }
    fn lighting_effects(&self) -> &'static [Effect] {
        &[]
    }
    fn set_lighting(&mut self, _l: &Lighting) -> Result<(), DeviceError> {
        Err(DeviceError::Unsupported)
    }
    /// Salidas con luz propia dentro del aparato (vacío = una sola luz).
    fn zones(&self) -> &'static [&'static str] {
        &[]
    }
    /// Una luz para cada una de `zones`, en su orden.
    fn set_zones(&mut self, _l: &[Lighting]) -> Result<(), DeviceError> {
        Err(DeviceError::Unsupported)
    }
    /// Como `set_zones`, pero la luz recorre una vez la salida `zone` de punta a punta. Mientras dura
    /// (`anim::SWEEP_S`) no se le puede mandar nada más: cualquier orden la haría empezar de nuevo.
    fn sweep(&mut self, _zone: usize, _l: &[Lighting]) -> Result<(), DeviceError> {
        Err(DeviceError::Unsupported)
    }
    fn settings(&mut self) -> Vec<Setting> {
        vec![]
    }
    fn apply_setting(&mut self, _key: &str, _v: &SettingValue) -> Result<(), DeviceError> {
        Err(DeviceError::Unsupported)
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        None
    }
    /// `true` si aguanta que Nexo le mande un color fijo muchas veces por segundo
    /// (para llevar la respiración y el arcoíris a la vez en todos).
    fn fast_lighting(&self) -> bool {
        false
    }
    /// `true` si el propio aparato ya cambia de color poco a poco: se le manda el final de una vez.
    fn own_fade(&self) -> bool {
        false
    }
    /// Va a cargarse un perfil: olvida lo que sea propio del anterior. `true` si quiere los ajustes
    /// antes que la luz.
    fn new_profile(&mut self) -> bool {
        false
    }
    /// Olvida las escrituras que tuviera en espera (el usuario lo ha desactivado).
    fn discard_pending(&mut self) {}
}
