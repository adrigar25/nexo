//! Zona muerta del mando en Steam. La guarda en un archivo de texto por mando, y es la que aplica en sus
//! juegos: Nexo cambia solo esos dos números, y solo con Steam cerrado (si no, los pisaría al salir).

use std::path::{Path, PathBuf};
use std::{fs, io};

/// La barra de Steam va de 2000 a 18000, sobre 32767.
const FULL: f32 = 32767.0;
/// La que trae Steam para un mando de PS4 (en el archivo, `-1`).
pub const DEFAULT: i32 = 4096;
const KEYS: [&str; 2] = ["stick_left_deadzone", "stick_right_deadzone"];

/// Número de Steam para una zona muerta en %. Si la de serie ya la cubre, se deja la de serie.
pub fn value(percent: u32) -> i32 {
    let v = (percent as f32 / 100.0 * FULL).ceil() as i32;
    if v <= DEFAULT { -1 } else { v.clamp(2000, 18000) }
}

/// Dónde está el valor de `"clave"  "valor"`.
fn spot(text: &str, key: &str) -> Option<std::ops::Range<usize>> {
    let name = format!("\"{key}\"");
    let after = text.find(&name)? + name.len();
    let line = text[after..].split(['\r', '\n']).next()?;
    let open = after + line.find('"')? + 1;
    let close = open + text[open..after + line.len()].find('"')?;
    Some(open..close)
}

/// Lo que ignora ahora Steam en cada joystick, de 0 a 1.
pub fn read(text: &str) -> Option<[f32; 2]> {
    let one = |key| {
        let v: i32 = text[spot(text, key)?].parse().ok()?;
        Some(if v < 0 { DEFAULT } else { v } as f32 / FULL)
    };
    Some([one(KEYS[0])?, one(KEYS[1])?])
}

/// El mismo archivo con esas dos zonas muertas; lo demás queda igual, letra por letra.
pub fn with(text: &str, zones: [i32; 2]) -> Option<String> {
    let mut out = text.to_string();
    for (key, v) in KEYS.iter().zip(zones) {
        let at = spot(&out, key)?;
        out.replace_range(at, &v.to_string());
    }
    Some(out)
}

/// Los archivos de ese mando, uno por cuenta de Steam que lo haya usado.
pub fn files(steam: &Path, serial: &str) -> Vec<PathBuf> {
    let Ok(accounts) = fs::read_dir(steam.join(r"steamapps\common\Steam Controller Configs")) else { return vec![] };
    accounts.flatten().map(|a| a.path().join("config").join(format!("preferences_{serial}.vdf"))).filter(|f| f.is_file()).collect()
}

pub fn folder() -> Option<PathBuf> {
    crate::system::reg_string(windows::Win32::System::Registry::HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").map(PathBuf::from)
}

/// La menor de las zonas muertas puestas para ese mando; `None` si Steam no lo conoce.
pub fn zones(serial: &str) -> Option<[f32; 2]> {
    files(&folder()?, serial).iter().filter_map(|f| read(&fs::read_to_string(f).ok()?)).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])
}

/// Pone las zonas muertas en esos archivos. Guarda en `backup` cómo estaban la primera vez.
pub fn apply(files: &[PathBuf], zones: [i32; 2], backup: &Path) -> io::Result<()> {
    if files.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "Steam aún no conoce este mando"));
    }
    for f in files {
        let old = fs::read_to_string(f)?;
        let new = with(&old, zones).ok_or_else(|| io::Error::other("Steam ha cambiado su archivo"))?;
        if new == old {
            continue;
        }
        let account = f.ancestors().nth(2).and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
        let keep = backup.join(format!("steam-{account}-{}", f.file_name().unwrap_or_default().to_string_lossy()));
        if !keep.exists() {
            fs::create_dir_all(backup)?;
            fs::write(&keep, &old)?;
        }
        // Entero o nada: si se corta la luz, queda el de antes.
        let tmp = f.with_extension("nexo");
        fs::write(&tmp, new)?;
        fs::rename(&tmp, f)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\"ControllerPersonalization\"\n{\n\t\"name\"\t\t\"PS4 Controller\"\n\t\"stick_left_deadzone\"\t\t\"-1\"\n\t\"stick_right_deadzone\"\t\t\"-1\"\n\t\"rumble\"\t\t\"-1\"\n}\n";

    #[test]
    fn steam_keeps_its_own_when_it_is_enough() {
        assert_eq!(value(5), -1);
        assert_eq!(value(12), -1);
        assert_eq!(value(13), 4260);
        assert_eq!(value(90), 18000);
    }

    #[test]
    fn only_the_two_numbers_change() {
        assert_eq!(read(FILE).unwrap(), [0.12500381; 2]);
        let new = with(FILE, [-1, 5000]).unwrap();
        assert_eq!(new, FILE.replace("right_deadzone\"\t\t\"-1", "right_deadzone\"\t\t\"5000"));
        assert!((read(&new).unwrap()[1] - 0.1526).abs() < 1e-3);
        assert_eq!(with(&new, [-1, -1]).unwrap(), FILE);
        assert_eq!(with("otra cosa", [1, 1]), None);
        assert_eq!(read("\"stick_left_deadzone\"\n\"x\" \"3\""), None);
    }

    #[test]
    fn writes_every_account_and_keeps_the_first_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (steam, backup) = (dir.path().join("steam"), dir.path().join("copia"));
        for a in ["11", "22"] {
            let c = steam.join(r"steamapps\common\Steam Controller Configs").join(a).join("config");
            fs::create_dir_all(&c).unwrap();
            fs::write(c.join("preferences_ab.vdf"), FILE).unwrap();
        }
        let list = files(&steam, "ab");
        assert_eq!(list.len(), 2);
        assert!(files(&steam, "cd").is_empty());
        apply(&list, [4300, 5000], &backup).unwrap();
        apply(&list, [6000, 6000], &backup).unwrap();
        for f in &list {
            assert_eq!(fs::read_to_string(f).unwrap(), with(FILE, [6000, 6000]).unwrap());
            assert!(!f.with_extension("nexo").exists());
        }
        assert_eq!(fs::read_to_string(backup.join("steam-11-preferences_ab.vdf")).unwrap(), FILE);
        assert!(apply(&[], [1, 1], &backup).is_err());
    }
}
