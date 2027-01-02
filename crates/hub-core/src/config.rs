//! Preferencias de la app (aparte de los perfiles) y arranque con Windows.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

pub const FILE: &str = "ajustes.toml";
/// Nombre del valor en `HKCU\...\Run`.
pub const RUN_NAME: &str = "Nexo";

/// Aparatos que no reciben nada hasta que el usuario los activa: su protocolo no se ha
/// probado con alguien delante, y el teclado puede guardar cada cambio en su memoria.
pub const OPT_IN: &[&str] = &["ozone-keyboard", "lianli-galahad2"];

/// ¿Puede Nexo mandarle luces a este aparato?
pub fn allowed(enabled: &std::collections::BTreeSet<String>, id: &str) -> bool {
    !OPT_IN.contains(&id) || enabled.contains(id)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Aparatos de `OPT_IN` que el usuario ha activado.
    #[serde(default)]
    pub enabled: std::collections::BTreeSet<String>,
    /// Aplicar el perfil activo al iniciar sesión.
    pub apply_at_login: bool,
    /// Icono en la bandeja.
    pub tray: bool,
    /// Batería del ratón y de los cascos junto al reloj.
    pub tray_battery: bool,
    /// DPI rápidos del ratón.
    pub dpi_presets: Vec<i64>,
    /// Lo más que se fue solo del centro cada joystick del mando en todas las pruebas, en milésimas.
    pub sticks: Vec<u16>,
    /// Respiración: hasta dónde se apaga y hasta dónde se enciende, en %.
    pub breath_min: u8,
    pub breath_max: u8,
    /// Velocidad de cada efecto animado, en % (100 = la normal).
    pub anim_speed: std::collections::BTreeMap<String, u16>,
    /// Duración del ciclo del teclado en cada efecto, en ms, cuando los demás le siguen.
    pub anim_beat: std::collections::BTreeMap<String, u32>,
    /// Lo que tarda en cambiar de una luz a otra, en ms (0 = de golpe).
    pub fade_ms: u32,
    /// Descargar y poner sola la versión nueva de Nexo.
    pub auto_update: bool,
    /// Teclas y botones cambiados.
    pub remaps: Vec<crate::remap::Remap>,
    /// Salida de luz que alimenta cada pieza de la torre, contestado en la prueba de conectores.
    pub tower: std::collections::BTreeMap<String, String>,
    /// Los efectos que viajan dan la vuelta a la torre en vez de ir de delante atrás.
    pub tower_circle: bool,
}

impl Default for AppConfig {
    /// Nexo es la app principal: arranca con Windows salvo que se desactive.
    fn default() -> Self {
        AppConfig { apply_at_login: true, tray: true, tray_battery: false, auto_update: true, enabled: Default::default(), dpi_presets: vec![400, 800, 1600, 3200], remaps: vec![], sticks: vec![], tower: Default::default(), tower_circle: false, breath_min: 12, breath_max: 100, fade_ms: 800, anim_speed: Default::default(), anim_beat: Default::default() }
    }
}

impl AppConfig {
    pub fn tuning(&self) -> crate::anim::Tuning {
        crate::anim::Tuning { breath: crate::anim::Breath::new(self.breath_min, self.breath_max), speed: self.anim_speed.clone(), beat: self.anim_beat.clone(), fade_ms: self.fade_ms.min(crate::fade::MAX_MS) }
    }

    /// Nunca falla: si no existe o está roto, los valores por defecto.
    pub fn load(dir: &Path) -> AppConfig {
        std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let tmp = dir.join("ajustes.toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, dir.join(FILE))
    }
}

/// Valores de arranque del usuario (falso en las pruebas).
pub trait RunKey {
    fn set(&self, name: &str, cmd: &str) -> io::Result<()>;
    fn remove(&self, name: &str) -> io::Result<()>;
}

/// Orden de arranque que corresponde a las preferencias; `None` = no arrancar.
pub fn autostart_command(c: &AppConfig, agent: &Path) -> Option<String> {
    let mut cmd = format!("\"{}\"", agent.display());
    if c.apply_at_login {
        cmd.push_str(" --apply");
    }
    if c.tray {
        cmd.push_str(" --tray");
    }
    (c.apply_at_login || c.tray).then_some(cmd)
}

pub fn sync_autostart(run: &dyn RunKey, c: &AppConfig, agent: &Path) -> io::Result<()> {
    match autostart_command(c, agent) {
        Some(cmd) => run.set(RUN_NAME, &cmd),
        None => run.remove(RUN_NAME),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn remaps_survive_a_save_and_load() {
        let dir = std::env::temp_dir().join(format!("nexo-remap-{}", std::process::id()));
        let mut c = AppConfig::default();
        c.enabled.insert("ozone-keyboard".into());
        assert!(crate::remap::set(&mut c.remaps, "CapsLock", "Escape") && crate::remap::set(&mut c.remaps, "Insert", ""));
        c.save(&dir).unwrap();
        assert_eq!(AppConfig::load(&dir), c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[derive(Default)]
    struct FakeRun(RefCell<Option<String>>);
    impl RunKey for FakeRun {
        fn set(&self, _n: &str, cmd: &str) -> io::Result<()> {
            *self.0.borrow_mut() = Some(cmd.into());
            Ok(())
        }
        fn remove(&self, _n: &str) -> io::Result<()> {
            *self.0.borrow_mut() = None;
            Ok(())
        }
    }
    fn run(apply_at_login: bool, tray: bool) -> Option<String> {
        let r = FakeRun(RefCell::new(Some("viejo".into())));
        sync_autostart(&r, &AppConfig { apply_at_login, tray, ..Default::default() }, Path::new(r"C:\Mi carpeta\nexo-agent.exe")).unwrap();
        r.0.into_inner()
    }

    #[test]
    fn autostart_off_removes() {
        assert_eq!(run(false, false), None);
    }
    #[test]
    fn autostart_apply_only() {
        assert_eq!(run(true, false).as_deref(), Some(r#""C:\Mi carpeta\nexo-agent.exe" --apply"#));
    }
    #[test]
    fn autostart_with_tray() {
        assert_eq!(run(true, true).as_deref(), Some(r#""C:\Mi carpeta\nexo-agent.exe" --apply --tray"#));
        assert_eq!(run(false, true).as_deref(), Some(r#""C:\Mi carpeta\nexo-agent.exe" --tray"#), "solo bandeja no toca las luces");
    }
    #[test]
    fn config_roundtrip_and_broken_file() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(AppConfig::load(d.path()), AppConfig::default());
        let c = AppConfig { apply_at_login: true, tray: false, enabled: ["ozone-keyboard".to_string()].into(), ..Default::default() };
        c.save(d.path()).unwrap();
        assert_eq!(AppConfig::load(d.path()), c);
        std::fs::write(d.path().join(FILE), "roto [").unwrap();
        assert_eq!(AppConfig::load(d.path()), AppConfig::default());
    }
}
