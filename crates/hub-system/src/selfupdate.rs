//! Nexo se actualiza solo con las versiones publicadas en GitHub.
//!
//! Cada versión lleva `nexo.exe`, `nexo-agent.exe` y `version.toml`, que dice qué versión es y la
//! huella de cada archivo. Se descargan a la carpeta `nueva`, junto al programa, y solo se cambian
//! si las huellas coinciden y el programa nuevo arranca. El cambio lo hace el `nexo-agent` nuevo:
//! cierra el viejo, guarda sus archivos como `.anterior`, pone los nuevos y vuelve a abrir.
//! Si algo falla, deja los de antes.
//!
//! Se usan los enlaces públicos de descarga y nunca `api.github.com`, que solo admite 60 consultas por
//! hora para todo lo que haya en la misma conexión.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Proyecto de GitHub donde se publican las versiones.
pub const REPO: &str = "adrigar25/nexo";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FILES: [&str; 2] = ["nexo.exe", "nexo-agent.exe"];
const MANIFEST: &str = "version.toml";
/// Ningún archivo de Nexo llega ni de lejos a esto.
const MAX_BYTES: u64 = 80 * 1024 * 1024;
/// Cada cuánto se mira si hay versión nueva.
pub const EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

/// Si GitHub no contesta, se vuelve a mirar antes.
const RETRY: std::time::Duration = std::time::Duration::from_secs(15 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// Sin internet, GitHub saturado o descarga cortada: se arregla esperando.
    NoAnswer,
    /// Repetirlo enseguida daría lo mismo.
    Wrong(&'static str),
}

impl Trouble {
    /// Cuánto se espera para volver a intentarlo.
    pub fn wait(&self) -> std::time::Duration {
        if *self == Trouble::NoAnswer { RETRY } else { EVERY }
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Trouble::NoAnswer => "GitHub no contesta ahora. Se volverá a mirar en un rato",
            Trouble::Wrong(why) => why,
        })
    }
}

/// Lo que se publica con cada versión.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Manifest {
    pub version: String,
    /// Novedades, en frases cortas.
    #[serde(default)]
    pub notes: Vec<String>,
    /// SHA-256 de cada archivo, en hexadecimal.
    pub sha256: std::collections::BTreeMap<String, String>,
}

/// `0.12.3` como números; `None` si no son exactamente tres.
fn numbers(v: &str) -> Option<[u32; 3]> {
    let n: Vec<u32> = v.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    n.try_into().ok()
}

pub fn is_newer(now: &str, other: &str) -> bool {
    matches!((numbers(now), numbers(other)), (Some(a), Some(b)) if b > a)
}

pub fn parse(text: &str) -> Option<Manifest> {
    let m: Manifest = toml::from_str(text).ok()?;
    let hex = |h: &String| h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit());
    (numbers(&m.version).is_some() && FILES.iter().all(|f| m.sha256.get(*f).is_some_and(hex))).then_some(m)
}

pub fn sha256(data: &[u8]) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.ok().ok()?;
    Some(out.iter().map(|b| format!("{b:02x}")).collect())
}

fn quiet(exe: impl AsRef<std::ffi::OsStr>) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new(exe);
    c.creation_flags(0x0800_0000); // Sin ventana de consola.
    c
}

/// `curl` de Windows, siempre por https.
pub(crate) fn curl() -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut c = quiet(Path::new(&root).join(r"System32\curl.exe"));
    c.args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15"]);
    c
}

/// `code` y `err` son los de `curl`: solo un 404 quiere decir que no hay nada publicado.
fn answer(code: Option<i32>, out: &str, err: &str) -> Result<Manifest, Trouble> {
    match code {
        Some(0) => parse(out).ok_or(Trouble::Wrong("La versión publicada está incompleta")),
        Some(22) if err.contains("404") => Err(Trouble::Wrong("Todavía no hay ninguna versión publicada")),
        _ => Err(Trouble::NoAnswer),
    }
}

/// La última versión publicada.
pub fn latest() -> Result<Manifest, Trouble> {
    let o = curl().args(["--max-time", "30", "--max-filesize", "65536", &format!("https://github.com/{REPO}/releases/latest/download/{MANIFEST}")]).output();
    let o = o.map_err(|_| Trouble::Wrong("Windows no ha podido abrir la conexión"))?;
    answer(o.status.code(), &String::from_utf8_lossy(&o.stdout), &String::from_utf8_lossy(&o.stderr))
}

/// Carpeta del programa en marcha.
pub fn here() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

fn new_dir(dir: &Path) -> PathBuf {
    dir.join("nueva")
}

/// Versión descargada, comprobada y lista para poner.
pub fn ready(dir: &Path) -> Option<Manifest> {
    let new = new_dir(dir);
    if new.join("fallo.txt").exists() {
        return None;
    }
    parse(&std::fs::read_to_string(new.join(MANIFEST)).ok()?).filter(|m| is_newer(VERSION, &m.version))
}

/// ¿Ya se intentó poner esta versión y no se pudo?
pub fn failed(dir: &Path, version: &str) -> bool {
    std::fs::read_to_string(new_dir(dir).join("fallo.txt")).is_ok_and(|v| v.lines().next() == Some(version))
}

/// Los archivos coinciden con lo que dice su versión.
fn intact(folder: &Path, m: &Manifest) -> bool {
    FILES.iter().all(|f| std::fs::read(folder.join(f)).ok().and_then(|b| sha256(&b)).is_some_and(|h| h.eq_ignore_ascii_case(&m.sha256[*f])))
}

/// Descarga `m` y la deja lista. No cambia nada del programa en marcha.
pub fn download(dir: &Path, m: &Manifest) -> Result<(), Trouble> {
    let disk = |_| Trouble::Wrong("No se ha podido guardar la descarga");
    let part = dir.join("nueva.parcial");
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(disk)?;
    let got = FILES.iter().try_for_each(|f| {
        let url = format!("https://github.com/{REPO}/releases/download/v{}/{f}", m.version);
        let o = curl().args(["--max-time", "600", "--max-filesize", &MAX_BYTES.to_string(), "-o"]).arg(part.join(f)).arg(url).output();
        o.is_ok_and(|o| o.status.success()).then_some(()).ok_or(Trouble::NoAnswer)
    });
    let done = got.and_then(|_| if intact(&part, m) { Ok(()) } else { Err(Trouble::Wrong("La descarga no coincide con lo publicado")) }).and_then(|_| {
        // Última comprobación: el programa nuevo arranca en este PC y dice ser esa versión.
        let ok = quiet(part.join(FILES[1])).args(["--version", &m.version]).status().is_ok_and(|s| s.success());
        if ok { Ok(()) } else { Err(Trouble::Wrong("La versión nueva no arranca")) }
    });
    let done = done.and_then(|_| {
        std::fs::write(part.join(MANIFEST), text(m)).map_err(disk)?;
        let _ = std::fs::remove_dir_all(new_dir(dir));
        std::fs::rename(&part, new_dir(dir)).map_err(disk)
    });
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    done
}

fn text(m: &Manifest) -> String {
    let list = |v: &[String]| v.iter().map(|n| format!("{n:?}")).collect::<Vec<_>>().join(", ");
    let sums: String = m.sha256.iter().map(|(k, v)| format!("{k:?} = {v:?}\n")).collect();
    format!("version = {:?}\nnotes = [{}]\n\n[sha256]\n{sums}", m.version, list(&m.notes))
}

/// Cómo estaba la ventana al empezar a actualizar, para dejarla igual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Open,
    Hidden,
    Closed,
}

impl Window {
    pub fn arg(self) -> &'static str {
        match self {
            Window::Open => "abierta",
            Window::Hidden => "escondida",
            Window::Closed => "cerrada",
        }
    }
    pub fn from_arg(s: &str) -> Option<Window> {
        [Window::Open, Window::Hidden, Window::Closed].into_iter().find(|w| w.arg() == s)
    }
}

/// Lanza el cambio de versión y vuelve enseguida: el programa nuevo pedirá a este que se cierre.
pub fn launch(dir: &Path, window: Window) -> io::Result<()> {
    let new = new_dir(dir);
    quiet(new.join(FILES[1])).args(["--install", window.arg()]).current_dir(dir).spawn().map(|_| ())
}

/// Pone los archivos de `new` en `dir`, guardando los de antes. Si uno falla, los deja como estaban.
fn swap(dir: &Path, new: &Path) -> io::Result<()> {
    let old = |f: &str| dir.join(format!("{f}.anterior"));
    let mut done: Vec<&str> = vec![];
    let r = FILES.iter().try_for_each(|f| {
        match std::fs::remove_file(old(f)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        std::fs::rename(dir.join(f), old(f))?;
        done.push(f);
        std::fs::copy(new.join(f), dir.join(f)).map(|_| ())
    });
    if r.is_err() {
        restore(dir, &done);
    }
    r
}

fn restore(dir: &Path, files: &[&str]) {
    for f in files {
        let _ = std::fs::remove_file(dir.join(f));
        let _ = std::fs::rename(dir.join(format!("{f}.anterior")), dir.join(f));
    }
}

/// El cambio de versión, ya dentro del `nexo-agent` nuevo (en `nueva`). `closed` cierra el Nexo
/// viejo y dice si lo ha conseguido; `open` vuelve a abrir el que quede.
pub fn install(new: &Path, closed: impl FnOnce() -> bool, open: impl FnOnce(&Path)) -> Result<(), String> {
    let dir = new.parent().ok_or("carpeta desconocida")?;
    let m = std::fs::read_to_string(new.join(MANIFEST)).ok().and_then(|t| parse(&t)).ok_or("no hay ninguna versión lista")?;
    let r = if !intact(new, &m) {
        Err("los archivos han cambiado desde la descarga".to_string())
    } else if !closed() {
        Err("Nexo no se ha cerrado a tiempo".to_string())
    } else {
        swap(dir, new).map_err(|e| e.to_string()).and_then(|_| {
            // Lo copiado es lo publicado; si no, vuelven los de antes.
            if intact(dir, &m) { Ok(()) } else { restore(dir, &FILES); Err("la copia no ha salido bien".into()) }
        })
    };
    if let Err(e) = &r {
        let _ = std::fs::write(new.join("fallo.txt"), format!("{}\n{e}\n", m.version));
    }
    // Pase lo que pase, Nexo queda abierto: lleva la bomba y las luces.
    open(dir);
    r
}

/// Al arrancar: si este es el programa recién puesto, borra la descarga y devuelve sus novedades.
pub fn just_updated(dir: &Path) -> Option<Manifest> {
    let new = new_dir(dir);
    let m = parse(&std::fs::read_to_string(new.join(MANIFEST)).ok()?)?;
    if m.version != VERSION {
        return None;
    }
    // El instalador puede seguir cerrándose un instante.
    for _ in 0..20 {
        if std::fs::remove_dir_all(&new).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(v: &str, a: &[u8], b: &[u8]) -> Manifest {
        Manifest { version: v.into(), notes: vec!["Dice «hola» y \"adiós\"".into()], sha256: [(FILES[0].to_string(), sha256(a).unwrap()), (FILES[1].to_string(), sha256(b).unwrap())].into() }
    }

    /// Un Nexo viejo instalado y uno nuevo descargado.
    fn stage(m: &Manifest) -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let new = new_dir(t.path());
        std::fs::create_dir(&new).unwrap();
        for f in FILES {
            std::fs::write(t.path().join(f), format!("viejo {f}")).unwrap();
        }
        std::fs::write(new.join(FILES[0]), b"n1").unwrap();
        std::fs::write(new.join(FILES[1]), b"n2").unwrap();
        std::fs::write(new.join(MANIFEST), text(m)).unwrap();
        (t, new)
    }
    fn read(d: &Path, f: &str) -> String {
        std::fs::read_to_string(d.join(f)).unwrap()
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("0.9.9", "0.10.0") && is_newer("1.2.3", "v1.2.4"));
        assert!(!is_newer("1.2.3", "1.2.3") && !is_newer("1.2.3", "1.2.2"));
        assert!(!is_newer("1.2.3", "2.0") && !is_newer("1.2.3", "2.0.0-beta") && !is_newer("1.2.3", ""));
    }

    #[test]
    fn a_busy_github_is_not_an_empty_one_and_is_asked_again_soon() {
        let busy = |e| answer(Some(22), "", e).unwrap_err();
        for e in ["curl: (22) The requested URL returned error: 429", "curl: (22) The requested URL returned error: 503"] {
            assert_eq!(busy(e), Trouble::NoAnswer);
        }
        assert_eq!(answer(Some(6), "", "").unwrap_err().wait(), RETRY, "sin internet");
        assert_eq!(busy("curl: (22) The requested URL returned error: 404").wait(), EVERY);
        assert!(answer(Some(0), &text(&manifest("9.0.0", b"1", b"2")), "").is_ok());
    }

    #[test]
    fn a_known_text_has_its_known_fingerprint() {
        assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn the_description_survives_being_saved_and_must_be_whole() {
        let m = manifest("9.0.0", b"1", b"2");
        assert_eq!(parse(&text(&m)), Some(m.clone()));
        assert_eq!(parse("version = \"9.0.0\"\n[sha256]\n\"nexo.exe\" = \"00\""), None, "falta un archivo");
        assert_eq!(parse(&text(&Manifest { version: "../9".into(), ..m })), None, "la versión va en la dirección: solo números");
    }

    #[test]
    fn installing_keeps_the_old_files_and_reopens() {
        let (t, new) = stage(&manifest("9.0.0", b"n1", b"n2"));
        assert_eq!(ready(t.path()).unwrap().version, "9.0.0");
        let mut opened = false;
        install(&new, || true, |_| opened = true).unwrap();
        assert_eq!((read(t.path(), "nexo.exe"), read(t.path(), "nexo-agent.exe")), ("n1".into(), "n2".into()));
        assert_eq!(read(t.path(), "nexo.exe.anterior"), "viejo nexo.exe");
        assert!(opened);
    }

    #[test]
    fn a_tampered_download_or_a_nexo_that_does_not_close_changes_nothing() {
        for (m, closes) in [(manifest("9.0.0", b"otro", b"n2"), true), (manifest("9.0.0", b"n1", b"n2"), false)] {
            let (t, new) = stage(&m);
            let mut opened = false;
            assert!(install(&new, || closes, |_| opened = true).is_err());
            assert_eq!(read(t.path(), "nexo.exe"), "viejo nexo.exe");
            assert!(opened, "aun así Nexo queda abierto");
            assert!(ready(t.path()).is_none() && failed(t.path(), "9.0.0"), "no lo intenta una y otra vez");
        }
    }

    #[test]
    fn if_the_second_file_cannot_be_placed_both_go_back() {
        let (t, new) = stage(&manifest("9.0.0", b"n1", b"n2"));
        std::fs::remove_file(new.join(FILES[1])).unwrap();
        assert!(swap(t.path(), &new).is_err());
        assert_eq!((read(t.path(), "nexo.exe"), read(t.path(), "nexo-agent.exe")), ("viejo nexo.exe".into(), "viejo nexo-agent.exe".into()));
    }

    #[test]
    fn the_new_nexo_cleans_up_after_itself() {
        let (t, new) = stage(&manifest(VERSION, b"n1", b"n2"));
        assert!(ready(t.path()).is_none(), "ya es esta");
        assert_eq!(just_updated(t.path()).unwrap().version, VERSION);
        assert!(!new.exists() && just_updated(t.path()).is_none());
    }
}
