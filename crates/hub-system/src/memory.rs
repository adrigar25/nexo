//! Módulos de memoria instalados. Solo lee lo que Windows ya sabe; no toca los módulos.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    pub part: String,
    pub gb: u32,
    pub mhz: u32,
    pub slot: String,
}

/// Líneas `modelo|bytes|MHz|ranura`, una por módulo.
pub fn parse_modules(text: &str) -> Vec<Module> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('|').map(str::trim).collect();
            let [part, bytes, mhz, slot] = f[..] else { return None };
            let gb = (bytes.parse::<u64>().ok()? as f64 / 1_073_741_824.0).round() as u32;
            (!part.is_empty() && gb > 0).then(|| Module { part: part.into(), gb, mhz: mhz.parse().unwrap_or(0), slot: slot.into() })
        })
        .collect()
}

/// Filas para la tarjeta: módulos, total, velocidad y modelo.
pub fn summary(mods: &[Module]) -> Vec<(String, String)> {
    let Some(first) = mods.first() else { return vec![] };
    let same = mods.iter().all(|m| m.gb == first.gb);
    let list = if same { format!("{} × {} GB", mods.len(), first.gb) } else { mods.iter().map(|m| format!("{} GB", m.gb)).collect::<Vec<_>>().join(" + ") };
    let mut parts: Vec<&str> = mods.iter().map(|m| m.part.as_str()).collect();
    parts.dedup();
    let mut rows = vec![("Módulos".to_string(), list), ("Total".to_string(), format!("{} GB", mods.iter().map(|m| m.gb).sum::<u32>()))];
    if let Some(mhz) = mods.iter().map(|m| m.mhz).filter(|&v| v > 0).min() {
        rows.push(("Velocidad".to_string(), format!("{mhz} MHz")));
    }
    rows.push(("Modelo".to_string(), parts.join(", ")));
    rows
}

/// Pregunta a Windows qué módulos hay (PowerShell oculto; tarda un segundo, llamar desde un hilo).
pub fn modules() -> Vec<Module> {
    use std::os::windows::process::CommandExt;
    const PS: &str = "Get-CimInstance Win32_PhysicalMemory | ForEach-Object { $_.PartNumber + '|' + $_.Capacity + '|' + $_.ConfiguredClockSpeed + '|' + $_.DeviceLocator }";
    let out = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", PS]).creation_flags(0x0800_0000).output();
    out.map(|o| parse_modules(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "F4-3200C16-8GTZR  |8589934592|3200|DIMM_A2\r\nF4-3200C16-8GTZR|8589934592|3200|DIMM_B2\r\n\r\n";

    #[test]
    fn reads_one_module_per_line() {
        let m = parse_modules(TWO);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0], Module { part: "F4-3200C16-8GTZR".into(), gb: 8, mhz: 3200, slot: "DIMM_A2".into() });
        assert!(parse_modules("basura\n|x|y|\n").is_empty());
    }

    #[test]
    fn card_rows_for_a_matched_pair() {
        let rows = summary(&parse_modules(TWO));
        let get = |k: &str| rows.iter().find(|r| r.0 == k).map(|r| r.1.as_str());
        assert_eq!(get("Módulos"), Some("2 × 8 GB"));
        assert_eq!(get("Total"), Some("16 GB"));
        assert_eq!(get("Velocidad"), Some("3200 MHz"));
        assert_eq!(get("Modelo"), Some("F4-3200C16-8GTZR"));
    }

    #[test]
    fn mixed_sizes_are_listed_one_by_one() {
        let rows = summary(&parse_modules("A|8589934592|3200|1\nB|17179869184|2666|2\n"));
        assert_eq!(rows[0], ("Módulos".to_string(), "8 GB + 16 GB".to_string()));
        assert_eq!(rows[1].1, "24 GB");
        assert_eq!(rows[2].1, "2666 MHz", "manda el más lento");
        assert!(summary(&[]).is_empty());
    }
}
