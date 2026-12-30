//! Modelo de Hub PC: colores, aparatos y perfiles. Lógica pura, sin hardware.
pub mod anim;
pub mod battery;
pub mod beat;
pub mod color;
pub mod config;
pub mod device;
pub mod fade;
pub mod profile;
pub mod remap;

pub use color::{ColorError, Effect, Lighting, Rgb};
pub use config::AppConfig;
pub use device::*;
pub use profile::{Profile, ProfileStore};
