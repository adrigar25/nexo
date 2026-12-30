//! Perfiles con nombre y su almacenamiento en TOML.

use crate::{DeviceId, Effect, Lighting, Rgb, SettingValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

const FILE: &str = "profiles.toml";

/// Un perfil. En `lighting`, la clave `"*"` significa "Todo igual".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub lighting: BTreeMap<String, Lighting>,
    #[serde(default)]
    pub settings: BTreeMap<String, BTreeMap<String, SettingValue>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileStore {
    pub active: String,
    pub profiles: Vec<Profile>,
}

impl Default for ProfileStore {
    fn default() -> Self {
        let star = |effect, color, brightness| Profile {
            name: String::new(),
            lighting: BTreeMap::from([("*".to_string(), Lighting { effect, color, brightness })]),
            settings: BTreeMap::new(),
        };
        let named = |name: &str, p: Profile| Profile { name: name.to_string(), ..p };
        ProfileStore {
            active: "Normal".into(),
            profiles: vec![
                named("Normal", star(Effect::Static, Rgb::new(0xFF, 0x6A, 0x1A), 80)),
                named("Jugando", star(Effect::Static, Rgb::new(0xFF, 0x00, 0x00), 100)),
                named("Apagado", star(Effect::Off, Rgb::new(0, 0, 0), 0)),
            ],
        }
    }
}

impl ProfileStore {
    /// Lee `profiles.toml` de `dir`. Nunca falla: si no existe da los perfiles
    /// por defecto; si está roto, lo copia a `profiles.toml.bad` y da los de por defecto.
    pub fn load(dir: &Path) -> ProfileStore {
        let path = dir.join(FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return ProfileStore::default();
        };
        match toml::from_str::<ProfileStore>(&text) {
            Ok(mut s) if !s.profiles.is_empty() => {
                if !s.profiles.iter().any(|p| p.name == s.active) {
                    s.active = s.profiles[0].name.clone();
                }
                s
            }
            _ => {
                let _ = std::fs::write(dir.join("profiles.toml.bad"), &text);
                ProfileStore::default()
            }
        }
    }

    /// Guarda de forma atómica (archivo temporal + renombrar).
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let tmp = dir.join("profiles.toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, dir.join(FILE))
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == self.active)
    }

    /// Luz para un aparato (o una de sus salidas, `aparato/salida`) en el perfil activo:
    /// gana la de la salida, luego la del aparato y luego `"*"`.
    pub fn lighting_for(&self, id: &DeviceId) -> Option<Lighting> {
        let p = self.active_profile()?;
        let whole = id.as_str().split('/').next().unwrap_or_default();
        [id.as_str(), whole, "*"].into_iter().find_map(|k| p.lighting.get(k)).copied().map(Lighting::clamped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceId, Effect, Lighting, Rgb};
    use std::fs;

    fn red() -> Rgb { Rgb { r: 255, g: 0, b: 0 } }
    fn blue() -> Rgb { Rgb { r: 0, g: 0, b: 255 } }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let s = ProfileStore::load(dir.path());
        let names: Vec<_> = s.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Normal", "Jugando", "Apagado"]);
        assert_eq!(s.active, "Normal");
    }

    #[test]
    fn corrupt_file_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("profiles.toml"), "no es toml [").unwrap();
        let s = ProfileStore::load(dir.path());
        assert_eq!(s.active, "Normal");
        assert_eq!(s.profiles.len(), 3);
        let bad = fs::read_to_string(dir.path().join("profiles.toml.bad")).unwrap();
        assert_eq!(bad, "no es toml [");
    }

    #[test]
    fn out_of_range_values_clamped_on_load() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("profiles.toml"),
            r##"active = "X"
[[profiles]]
name = "X"
[profiles.lighting."*"]
effect = "static"
color = "#FF0000"
brightness = 250
"##,
        )
        .unwrap();
        let s = ProfileStore::load(dir.path());
        assert_eq!(s.lighting_for(&DeviceId("cpu".into())).unwrap().brightness, 100);
    }

    #[test]
    fn invalid_color_in_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("profiles.toml"),
            "active = \"X\"\n[[profiles]]\nname = \"X\"\n[profiles.lighting.\"*\"]\neffect = \"static\"\ncolor = \"#zzz\"\nbrightness = 50\n",
        )
        .unwrap();
        let s = ProfileStore::load(dir.path());
        assert_eq!(s.active, "Normal");
        assert!(dir.path().join("profiles.toml.bad").exists());
    }

    #[test]
    fn specific_overrides_star() {
        let mut p = Profile { name: "P".into(), lighting: Default::default(), settings: Default::default() };
        p.lighting.insert("*".into(), Lighting { effect: Effect::Static, color: red(), brightness: 100 });
        p.lighting.insert("ds4".into(), Lighting { effect: Effect::Static, color: blue(), brightness: 100 });
        let s = ProfileStore { active: "P".into(), profiles: vec![p] };
        assert_eq!(s.lighting_for(&DeviceId("ds4".into())).unwrap().color, blue());
        assert_eq!(s.lighting_for(&DeviceId("cpu".into())).unwrap().color, red());
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = ProfileStore::load(dir.path());
        s.active = "Jugando".into();
        s.profiles[1].settings.entry("logi-mouse".into()).or_default()
            .insert("dpi".into(), crate::SettingValue::Int(1600));
        s.save(dir.path()).unwrap();
        let back = ProfileStore::load(dir.path());
        assert_eq!(back, s);
        assert!(!dir.path().join("profiles.toml.tmp").exists());
    }
}
