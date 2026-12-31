//! Versiones instaladas de cada componente. Solo lee: nunca instala nada.

use crate::selfupdate::curl;
use crate::system::{self, Date, Driver, Program, Target};

/// Lo que ha contestado la marca. Nunca se deduce de la antigüedad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Asking,
    Current,
    New(String),
    /// Hay una más nueva, pero no hace falta: se dice y no cuenta como pendiente.
    Optional(String),
    /// No se sabe, y por qué.
    Unknown(&'static str),
}

const NO_ANSWER: Check = Check::Unknown("No contesta");

#[derive(Debug, Clone)]
pub struct Component {
    pub icon: &'static str,
    pub name: &'static str,
    pub detail: String,
    pub version: String,
    pub date: Option<Date>,
    pub check: Check,
    pub button: &'static str,
    pub target: Target,
}

/// `3/17/2022` o `7-22-2026` (mes, día, año, como los guarda Windows en el registro).
pub fn parse_us_date(s: &str) -> Option<Date> {
    let mut it = s.trim().split(['/', '-']);
    let (m, d, y) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&d) && it.next().is_none()).then_some(Date { y, m, d })
}

/// `32.0.16.1088` → `610.88`, el número que usa NVIDIA.
pub fn nvidia_version(windows: &str) -> Option<String> {
    let parts: Vec<&str> = windows.split('.').collect();
    let [_, _, a, b] = parts[..] else { return None };
    let digits = format!("{a}{b:0>4}");
    if !digits.is_ascii() || !digits.bytes().all(|c| c.is_ascii_digit()) || digits.len() < 5 {
        return None;
    }
    let last = &digits[digits.len() - 5..];
    Some(format!("{}.{}", &last[..3], &last[3..]))
}

/// `17 mar 2022`.
pub fn date_text(d: Date) -> String {
    const M: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    format!("{} {} {}", d.d, M[(d.m as usize).clamp(1, 12) - 1], d.y)
}

/// La fecha del controlador más reciente de los de AMD.
pub fn chipset_date(drivers: &[Driver]) -> Option<Date> {
    drivers.iter().filter(|d| d.provider.starts_with("Advanced Micro") && d.name.starts_with("AMD")).filter_map(|d| parse_us_date(&d.date)).max()
}

/// Número de versión del JSON de la web de NVIDIA (`"Version" : "621.47"`).
pub fn nvidia_latest_from_json(s: &str) -> Option<String> {
    let rest = &s[s.find("\"Version\"")? + 9..];
    let rest = &rest[rest.find('"')? + 1..];
    let v = &rest[..rest.find('"')?];
    let ok = !v.is_empty() && v.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| v.to_string())
}

/// ¿`latest` es más nueva que `installed`? Compara por números (`99.10` < `100.01`).
pub fn is_newer(installed: &str, latest: &str) -> bool {
    let nums = |s: &str| s.split('.').map(|p| p.parse::<u32>().ok()).collect::<Option<Vec<u32>>>();
    matches!((nums(installed), nums(latest)), (Some(a), Some(b)) if b > a)
}

fn page(url: &str) -> Option<String> {
    let o = curl().args(["--max-time", "25", "--max-filesize", "8000000", "-A", "Nexo", url]).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Compara lo instalado con lo publicado.
pub fn verdict(installed: &str, latest: Option<String>) -> Check {
    match latest {
        Some(l) if is_newer(installed, &l) => Check::New(l),
        // Hay que poder comparar: si no, no se dice que esté al día.
        Some(l) if is_newer(&l, installed) || same(installed, &l) => Check::Current,
        _ => NO_ANSWER,
    }
}

fn same(a: &str, b: &str) -> bool {
    a == b && a.split('.').all(|p| p.parse::<u32>().is_ok())
}

/// La versión más alta de las que siguen a `before` en `text`.
fn highest_after(text: &str, before: &str) -> Option<String> {
    text.split(before)
        .skip(1)
        .map(|r| r[..r.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(r.len())].trim_matches('.').to_string())
        .filter(|v| v.contains('.') && same(v, v))
        .reduce(|a, b| if is_newer(&a, &b) { b } else { a })
}

/// Última versión del controlador para la RTX 4070 en Windows 11, preguntando a la web de NVIDIA.
fn nvidia_latest() -> Option<String> {
    nvidia_latest_from_json(&page("https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&psid=127&pfid=1015&osID=57&languageCode=1033&dch=1&upCRD=0&qnf=0&sort1=0&numberOfResults=1")?)
}

/// Los archivos de MSI: `MS-7C56` con la BIOS `1.90` es `7C56v19`, y las siguientes, `7C56v1A`, `7C56v1B`…
fn msi_file(board: &str, bios: &str) -> Option<(String, char)> {
    let code = board.split_once("(MS-")?.1.split_once(')')?.0;
    let (major, rest) = bios.split_once('.')?;
    let last = rest.chars().next()?;
    let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric());
    (ok(code) && ok(major) && last.is_ascii_alphanumeric()).then(|| (format!("{code}v{major}"), last.to_ascii_uppercase()))
}

/// De las respuestas `código dirección`: la última letra que existe. La instalada también tiene que
/// estar; si no, es que MSI no contesta como se espera.
fn msi_verdict(answers: &str, file: &str, now: char) -> Check {
    let there: Vec<char> = answers
        .lines()
        .filter_map(|l| l.strip_prefix("200 "))
        .filter_map(|u| u.rsplit_once(&format!("/{file}"))?.1.strip_suffix(".zip")?.chars().next())
        .collect();
    // Los dígitos van antes que las letras, también en su código.
    match there.iter().max() {
        Some(&l) if there.contains(&now) => if l > now { Check::New(format!("{}.{l}0", file.rsplit('v').next().unwrap_or_default())) } else { Check::Current },
        _ => NO_ANSWER,
    }
}

/// Pregunta a MSI qué archivos de BIOS tiene para esta placa. No descarga ninguno.
fn msi_bios(installed: &str) -> Check {
    let Some((file, now)) = system::board().and_then(|b| msi_file(&b, installed)) else { return NO_ANSWER };
    let mut c = curl();
    c.args(["-I", "--parallel", "--max-time", "30", "-w", "%{http_code} %{url_effective}\n"]);
    for l in ('0'..='9').chain('A'..='Z').filter(|l| *l >= now) {
        c.args(["-o", "NUL", &format!("https://download.msi.com/bos_exe/mb/{file}{l}.zip")]);
    }
    // Las que no existen dan 404 y curl acaba en error: es lo normal.
    c.output().map_or(NO_ANSWER, |o| msi_verdict(&String::from_utf8_lossy(&o.stdout), &file, now))
}

const GHUB_DATA: &str = r"C:\ProgramData\LGHUB";

/// `…ghub14` en los datos de G HUB: por ahí pide sus versiones.
fn ghub_line(current: &str) -> Option<u32> {
    let r = current.split_once("\"branch\"")?.1.split_once("_ghub")?.1;
    r[..r.find(|c: char| !c.is_ascii_digit())?].parse().ok()
}

fn ghub_latest() -> Option<String> {
    let n = ghub_line(&std::fs::read_to_string(format!(r"{GHUB_DATA}\current.json")).ok()?)?;
    // Cada tanto G HUB cambia de número: se mira también el siguiente.
    let found = [n, n + 1].into_iter().filter_map(|n| page(&format!("https://updates.ghub.logitechg.com/pipeline/v2/update/ghub{n}/win/public/update.json")));
    found.filter_map(|t| json_text(&t, "version")).reduce(|a, b| if is_newer(&a, &b) { b } else { a })
}

fn json_text(s: &str, key: &str) -> Option<String> {
    let r = s.split_once(&format!("\"{key}\""))?.1.split_once(':')?.1.trim_start().strip_prefix('"')?;
    Some(r[..r.find('"')?].to_string())
}

/// Firmware que trae `dfu.json` para el aparato `id` (`046d_c09b`).
fn dfu_version(json: &str, id: &str) -> Option<String> {
    // Cada bloque empieza por sus aparatos y sigue con su versión.
    json.split("\"interfaceInfos\"").skip(1).find(|b| b.contains(&format!("\"{id}\""))).and_then(|b| json_text(b, "version"))
}

/// El último firmware para ese aparato según G HUB, que lo guarda en el PC.
fn logitech_latest(id: &str) -> Option<String> {
    let dirs = |p: &std::path::Path| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    dirs(&std::path::Path::new(GHUB_DATA).join("depots"))
        .iter()
        .flat_map(|b| dirs(b))
        .filter_map(|d| dfu_version(&std::fs::read_to_string(d.join("dfu.json")).ok()?, id))
        .reduce(|a, b| if is_newer(&a, &b) { b } else { a })
}

/// Controladores que Windows Update tiene para este PC y aún no están puestos. Solo pregunta.
fn windows_offers() -> windows::core::Result<i32> {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::UpdateAgent::{IUpdateSession, UpdateSession};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let session: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)?;
        session.CreateUpdateSearcher()?.Search(&"IsInstalled=0 and IsHidden=0 and Type='Driver'".into())?.Updates()?.Count()
    }
}

/// Aparatos Logitech: su fila y con qué número los conoce G HUB.
pub const MOUSE: &str = "Ratón";
pub const RECEIVER: &str = "Receptor del ratón";
pub const HEADSET: &str = "Cascos";

/// Pregunta a la marca por `name`. Tarda lo que tarde internet; no instala ni descarga nada.
pub fn ask(name: &str, installed: &str) -> Check {
    match name {
        BIOS => msi_bios(installed),
        CHIPSET => verdict(installed, page("https://www.amd.com/en/support/downloads/drivers.html/chipsets/am4/b550.html").and_then(|t| highest_after(&t, "amd_chipset_software_"))),
        GPU => verdict(installed, nvidia_latest()),
        OTHERS => match windows_offers() {
            Ok(0) => Check::Current,
            Ok(1) => Check::New("1 controlador".into()),
            Ok(n) => Check::New(format!("{n} controladores")),
            Err(_) => NO_ANSWER,
        },
        GHUB => verdict(installed, ghub_latest()),
        // Nexo ya lleva la bomba, los ventiladores y las luces sin este programa.
        LCONNECT => optional(verdict(installed, page("https://lian-li.com/l-connect3/").and_then(|t| highest_after(&t, "L-Connect%203-x64-v")))),
        MOUSE => verdict(installed, logitech_latest("046d_c09b")),
        RECEIVER => verdict(installed, logitech_latest("046d_c547")),
        HEADSET => verdict(installed, logitech_latest("046d_0af7")),
        _ => NO_ANSWER,
    }
}

fn optional(c: Check) -> Check {
    match c {
        Check::New(v) => Check::Optional(v),
        c => c,
    }
}

const BIOS: &str = "BIOS de la placa";
const CHIPSET: &str = "Procesador y chipset";
const GPU: &str = "Gráfica";
const OTHERS: &str = "Otros controladores";
const GHUB: &str = "Logitech G HUB";
const LCONNECT: &str = "Refrigeración líquida";

/// Todo lo que se enseña en «Actualizaciones», con lo instalado. Lee el registro (unos milisegundos).
/// Lo de los aparatos Logitech lo pone después quien habla con ellos.
pub fn components() -> Vec<Component> {
    let (drivers, programs) = (system::drivers(), system::programs());
    let driver = |name: &str| drivers.iter().find(|d| d.name.contains(name));
    let program = |name: &str| programs.iter().find(|p: &&Program| p.name.starts_with(name)).map(|p| p.version.clone());
    let row = |icon, name, detail: &str, version: Option<String>, date: Option<Date>, button, target| Component {
        icon,
        name,
        detail: detail.into(),
        version: version.unwrap_or_else(|| "—".into()),
        date,
        check: Check::Asking,
        button,
        target,
    };
    let mut out = vec![];
    if let Some((v, d)) = system::bios() {
        out.push(row("\u{E950}", BIOS, "MSI MPG B550 Gaming Plus", Some(v), parse_us_date(&d), "Web de MSI", system::WEB_MSI));
    }
    if let Some(v) = program("AMD Chipset Software") {
        out.push(row("\u{E9F5}", CHIPSET, "Controladores de AMD", Some(v), chipset_date(&drivers), "Web de AMD", system::WEB_AMD));
    }
    if let Some(d) = driver("NVIDIA GeForce") {
        out.push(row("\u{E7F4}", GPU, &d.name, nvidia_version(&d.version), parse_us_date(&d.date), "NVIDIA App", system::NVIDIA));
    }
    out.push(row("\u{E772}", OTHERS, "Red, sonido y demás, en Windows Update", None, None, "Windows Update", system::WINDOWS_UPDATE));
    if let Some(v) = program(GHUB) {
        out.push(row("\u{E962}", MOUSE, "Firmware del ratón Logitech", None, None, "G HUB", system::G_HUB));
        out.push(row("\u{E88E}", RECEIVER, "Firmware del LIGHTSPEED", None, None, "G HUB", system::G_HUB));
        if driver("PRO X 2").is_some() {
            out.push(row("\u{E7F6}", HEADSET, "Firmware de los PRO X 2", None, None, "G HUB", system::G_HUB));
        }
        out.push(row("\u{E74C}", GHUB, "El programa del ratón y los cascos", Some(v), None, "G HUB", system::G_HUB));
    }
    if let Some(v) = program("L-Connect") {
        out.push(row("\u{E9CA}", LCONNECT, "Programa L-Connect 3", Some(v), None, "Web de Lian Li", system::WEB_LIAN_LI));
    }
    if let Some(v) = program("Ozone_BattleRoyale") {
        let mut c = row("\u{E765}", "Teclado", "Programa de Ozone Battle Royale", Some(v), None, "Ozone", system::OZONE);
        c.check = Check::Unknown("Ozone no lo publica");
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_dates_are_month_first() {
        assert_eq!(parse_us_date("03/17/2022"), Some(Date { y: 2022, m: 3, d: 17 }));
        assert_eq!(parse_us_date("7-22-2026"), Some(Date { y: 2026, m: 7, d: 22 }));
        assert_eq!(parse_us_date("22/7/2026"), None, "no hay mes 22");
        assert_eq!(parse_us_date(""), None);
    }

    #[test]
    fn nvidia_number_from_windows_version() {
        assert_eq!(nvidia_version("32.0.16.1088").as_deref(), Some("610.88"));
        assert_eq!(nvidia_version("31.0.15.5222").as_deref(), Some("552.22"));
        assert_eq!(nvidia_version("raro"), None);
    }

    #[test]
    fn only_a_real_answer_says_it_is_up_to_date() {
        let v = |a, b: Option<&str>| verdict(a, b.map(Into::into));
        assert_eq!(v("2.0.25.0", Some("2.2.1")), Check::New("2.2.1".into()));
        assert_eq!(v("8.11.26.148", Some("8.11.26.148")), Check::Current);
        assert_eq!(v("2026.8.1050085", Some("2026.8.1050084")), Check::Current, "lo publicado va por detrás");
        assert_eq!(v("1.0", None), NO_ANSWER, "sin internet no se sabe");
        assert_eq!(v("—", Some("1.0")), NO_ANSWER);
        assert_eq!(v("raro", Some("raro")), NO_ANSWER);
    }

    #[test]
    fn msi_names_its_files_after_the_version() {
        let (file, now) = msi_file("MPG B550 GAMING PLUS (MS-7C56)", "1.90").unwrap();
        assert_eq!((file.as_str(), now), ("7C56v1", '9'));
        assert_eq!(msi_file("Otra placa", "1.90"), None);
        let a = |have: &str| have.chars().map(|l| format!("200 https://download-2.msi.com/bos_exe/mb/7C56v1{l}.zip\n")).collect::<String>() + "404 https://download-2.msi.com/bos_exe/mb/7C56v1M.zip\n";
        assert_eq!(msi_verdict(&a("9ACL"), &file, now), Check::New("1.L0".into()));
        assert_eq!(msi_verdict(&a("9"), &file, now), Check::Current);
        assert_eq!(msi_verdict(&a("AB"), &file, now), NO_ANSWER, "ni siquiera está la instalada");
        assert_eq!(msi_verdict("403 https://download.msi.com/bos_exe/mb/7C56v19.zip\n", &file, now), NO_ANSWER);
    }

    #[test]
    fn reads_the_version_from_each_page() {
        assert_eq!(highest_after("x amd_chipset_software_8.10.1.2.exe y amd_chipset_software_8.11.26.148.exe", "amd_chipset_software_").as_deref(), Some("8.11.26.148"));
        assert_eq!(highest_after("L3_CX/20261210-L-Connect%203-x64-v2.2.1-864eae7d.exe", "L-Connect%203-x64-v").as_deref(), Some("2.2.1"));
        assert_eq!(highest_after("nada", "v"), None);
        assert_eq!(ghub_line(r#"{ "buildId": "900715", "branch": "staging/2026_8_ghub14", "x": 1 }"#), Some(14));
        assert_eq!(json_text(r#"{"version": "2026.8.1050085"}"#, "version").as_deref(), Some("2026.8.1050085"));
    }

    #[test]
    fn an_optional_program_is_never_pending() {
        assert_eq!(optional(Check::New("2.2.1".into())), Check::Optional("2.2.1".into()));
        assert_eq!(optional(Check::Current), Check::Current);
        assert_eq!(optional(NO_ANSWER), NO_ANSWER);
    }

    #[test]
    fn the_cooler_leads_to_the_web() {
        // Su actualizador pregunta a una dirección retirada: abrir el programa no sirve de nada.
        if let Some(c) = components().iter().find(|c| c.name == LCONNECT) {
            assert_eq!(c.target, system::WEB_LIAN_LI);
        }
    }

    #[test]
    fn each_device_has_its_own_firmware() {
        let j = r#"{"contents":[{"interfaceInfos":[{"interfaceId":"046d_0af7","updatable":true}],"version":"1.2.2","minVersion":""},
            {"interfaceInfos":[{"interfaceId":"046d_0af7_1a"}],"version":"1.3.0"}]}"#;
        assert_eq!(dfu_version(j, "046d_0af7").as_deref(), Some("1.2.2"));
        assert_eq!(dfu_version(j, "046d_0af7_1a").as_deref(), Some("1.3.0"));
        assert_eq!(dfu_version(j, "046d_c09b"), None);
    }

    #[test]
    #[ignore = "pregunta a las marcas"]
    fn real_answers() {
        std::thread::scope(|s| {
            for c in components() {
                s.spawn(move || {
                    let t = std::time::Instant::now();
                    let r = if c.check == Check::Asking { ask(c.name, &c.version) } else { c.check };
                    println!("{} | {} | {r:?} | {:.1} s", c.name, c.version, t.elapsed().as_secs_f32());
                });
            }
        });
        for id in ["046d_c09b", "046d_c547", "046d_0af7"] {
            println!("{id}: {:?}", logitech_latest(id));
        }
    }

    #[test]
    fn nvidia_latest_reads_the_version_field() {
        let json = r#"{ "Success" : "1", "IDS" : [{ "downloadInfo": { "Release" : "620", "Version" : "621.47", "DisplayVersion" : "" }}]}"#;
        assert_eq!(nvidia_latest_from_json(json).as_deref(), Some("621.47"));
        assert_eq!(nvidia_latest_from_json("<html>error</html>"), None);
        assert_eq!(nvidia_latest_from_json(r#""Version" : "raro""#), None);
    }

    #[test]
    fn newer_compares_numbers_not_text() {
        assert!(is_newer("610.88", "621.47"));
        assert!(!is_newer("621.47", "621.47"));
        assert!(!is_newer("621.47", "610.88"));
        assert!(is_newer("99.10", "100.01"));
        assert!(!is_newer("—", "621.47"), "sin versión instalada no se puede decir");
    }

    #[test]
    fn spanish_dates() {
        assert_eq!(date_text(Date { y: 2022, m: 3, d: 17 }), "17 mar 2022");
    }

    #[test]
    fn chipset_uses_newest_amd_driver() {
        let d = |name: &str, provider: &str, date: &str| Driver { name: name.into(), provider: provider.into(), version: "1".into(), date: date.into() };
        let list = [
            d("AMD PCI", "Advanced Micro Devices", "10-27-2022"),
            d("AMD PCI", "Advanced Micro Devices", "10-27-2022"),
            d("AMD GPIO Controller", "Advanced Micro Devices, Inc", "4-5-2024"),
            d("Otro", "Microsoft", "1-1-2026"),
        ];
        assert_eq!(chipset_date(&list), Some(Date { y: 2024, m: 4, d: 5 }));
        assert_eq!(chipset_date(&[]), None);
    }
}
