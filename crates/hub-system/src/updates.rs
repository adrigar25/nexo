//! Versiones instaladas de cada componente. Solo lee: nunca instala nada.

use crate::system::{self, Date, Driver, Program, Target};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    /// Dos años o más: conviene mirarlo.
    Old(i32),
    Recent,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct Component {
    pub icon: &'static str,
    pub name: &'static str,
    pub detail: String,
    pub version: String,
    pub date: Option<Date>,
    pub age: Age,
    pub button: &'static str,
    pub target: Target,
    /// Última versión publicada, si se ha podido consultar (solo la gráfica).
    pub latest: Option<String>,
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

/// Años cumplidos entre `d` y `today`.
pub fn age(d: Option<Date>, today: Date) -> Age {
    let Some(d) = d else { return Age::Unknown };
    let years = today.y - d.y - i32::from((today.m, today.d) < (d.m, d.d));
    if years >= 2 { Age::Old(years) } else { Age::Recent }
}

/// `17 mar 2022`.
pub fn date_text(d: Date) -> String {
    const M: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    format!("{} {} {}", d.d, M[(d.m as usize).clamp(1, 12) - 1], d.y)
}

/// El controlador más reciente de los de AMD, y cuántos hay.
pub fn chipset(drivers: &[Driver]) -> Option<(usize, Option<Date>)> {
    let amd: Vec<&Driver> = drivers.iter().filter(|d| d.provider.starts_with("Advanced Micro") && d.name.starts_with("AMD")).collect();
    let names: std::collections::BTreeSet<&str> = amd.iter().map(|d| d.name.as_str()).collect();
    (!amd.is_empty()).then(|| (names.len(), amd.iter().filter_map(|d| parse_us_date(&d.date)).max()))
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

/// Última versión del controlador para la RTX 4070 en Windows 11, preguntando a la web de NVIDIA.
/// Solo lee; tarda lo que tarde internet (máximo 15 s). Sin internet, `None`.
pub fn nvidia_latest() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const URL: &str = "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&psid=127&pfid=1015&osID=57&languageCode=1033&dch=1&upCRD=0&qnf=0&sort1=0&numberOfResults=1";
    let o = std::process::Command::new("curl.exe").args(["-s", "--max-time", "15", URL]).creation_flags(0x0800_0000).output().ok()?;
    nvidia_latest_from_json(&String::from_utf8_lossy(&o.stdout))
}

/// Todo lo que se enseña en «Actualizaciones». Lee el registro (unos milisegundos).
pub fn components() -> Vec<Component> {
    let (drivers, programs, today) = (system::drivers(), system::programs(), system::today());
    let driver = |name: &str| drivers.iter().find(|d| d.name.contains(name));
    let program = |name: &str| programs.iter().find(|p: &&Program| p.name.starts_with(name)).map(|p| p.version.clone());
    let row = |icon, name, detail: &str, version: Option<String>, date: Option<Date>, button, target| Component {
        icon,
        name,
        detail: detail.into(),
        version: version.unwrap_or_else(|| "—".into()),
        date,
        age: age(date, today),
        button,
        target,
        latest: None,
    };
    let mut out = vec![];
    if let Some((v, d)) = system::bios() {
        out.push(row("\u{E950}", "BIOS de la placa", "MSI MPG B550 Gaming Plus", Some(v), parse_us_date(&d), "Web de MSI", system::WEB_MSI));
    }
    if let Some((n, d)) = chipset(&drivers) {
        out.push(row("\u{E9F5}", "Procesador y chipset", "Controladores de AMD", Some(format!("{n} controladores")), d, "Web de AMD", system::WEB_AMD));
    }
    if let Some(d) = driver("NVIDIA GeForce") {
        out.push(row("\u{E7F4}", "Gráfica", &d.name, nvidia_version(&d.version), parse_us_date(&d.date), "NVIDIA App", system::NVIDIA));
    }
    if let Some(d) = driver("PRO X 2") {
        out.push(row("\u{E7F6}", "Cascos", "Logitech PRO X 2 LIGHTSPEED", Some(d.version.clone()), parse_us_date(&d.date), "G HUB", system::G_HUB));
    }
    if let Some(v) = program("Logitech G HUB") {
        out.push(row("\u{E962}", "Ratón y receptor", "Los actualiza G HUB", Some(format!("G HUB {v}")), None, "G HUB", system::G_HUB));
    }
    if let Some(v) = program("L-Connect") {
        out.push(row("\u{E9CA}", "Refrigeración líquida", "La actualiza L-Connect 3", Some(format!("L-Connect {v}")), None, "L-Connect 3", system::L_CONNECT));
    }
    if let Some(v) = program("Ozone_BattleRoyale") {
        out.push(row("\u{E765}", "Teclado", "Ozone Battle Royale", Some(format!("Ozone {v}")), None, "Ozone", system::OZONE));
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    const HOY: Date = Date { y: 2026, m: 12, d: 29 };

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
    fn old_means_two_full_years() {
        assert_eq!(age(parse_us_date("3/17/2022"), HOY), Age::Old(4));
        assert_eq!(age(parse_us_date("12/29/2024"), HOY), Age::Old(2));
        assert_eq!(age(parse_us_date("12/30/2024"), HOY), Age::Recent);
        assert_eq!(age(None, HOY), Age::Unknown);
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
        assert_eq!(chipset(&list), Some((2, Some(Date { y: 2024, m: 4, d: 5 }))), "repetidos cuentan una vez");
        assert_eq!(chipset(&[]), None);
    }
}
