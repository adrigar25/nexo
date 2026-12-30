//! Batería del ratón y de los cascos, para los iconos junto al reloj. Con la ventana abierta la
//! escribe Nexo en un fichero y el icono la lee de ahí: así no hay dos programas preguntando.

use std::path::Path;
use std::time::Duration;

pub const FILE: &str = "bateria.txt";
/// Con esta carga o menos, se avisa.
pub const LOW: u8 = 20;

/// Nombres de los dos datos de una batería entre los sensores de un aparato.
pub const LEVEL: &str = "Batería";
pub const CHARGING: &str = "Cargando";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charge {
    pub pct: u8,
    /// Enchufado: cargando, o ya lleno.
    pub charging: bool,
}

impl Charge {
    pub fn new(pct: u8, charging: bool) -> Charge {
        Charge { pct: pct.min(100), charging }
    }

    pub fn from_sensors(sensors: &[crate::Sensor]) -> Option<Charge> {
        let get = |label| sensors.iter().find(|s| s.label == label).and_then(|s| s.value);
        Some(Charge::new(get(LEVEL)?.round() as u8, get(CHARGING) == Some(1.0)))
    }

    /// Queda poca y no está enchufado.
    pub fn low(self) -> bool {
        self.pct <= LOW && !self.charging
    }
}

/// `None` = apagado o sin poder leerse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Batteries {
    pub mouse: Option<Charge>,
    pub headset: Option<Charge>,
}

impl Batteries {
    pub fn to_text(self) -> String {
        let n = |v: Option<Charge>| v.map_or(String::new(), |v| format!("{}{}", v.pct, if v.charging { " cargando" } else { "" }));
        format!("raton={}\ncascos={}\n", n(self.mouse), n(self.headset))
    }

    pub fn parse(text: &str) -> Batteries {
        let get = |key: &str| {
            let v = text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='))?;
            let (pct, charging) = match v.trim().strip_suffix(" cargando") {
                Some(v) => (v, true),
                None => (v.trim(), false),
            };
            pct.parse::<u8>().ok().filter(|v| *v <= 100).map(|v| Charge::new(v, charging))
        };
        Batteries { mouse: get("raton"), headset: get("cascos") }
    }

    /// Al ratón dormido se le deja lo último que se supo: no contesta hasta que se mueve.
    pub fn or_known(self, before: Batteries) -> Batteries {
        Batteries { mouse: self.mouse.or(before.mouse.map(|c| Charge::new(c.pct, false))), ..self }
    }

    pub fn save(self, dir: &Path) -> std::io::Result<()> {
        let tmp = dir.join("bateria.txt.tmp");
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(&tmp, dir.join(FILE))
    }

    /// Lo que dejó Nexo, si es reciente: si es viejo, Nexo está cerrado.
    pub fn load_fresh(dir: &Path, max_age: Duration) -> Option<Batteries> {
        let path = dir.join(FILE);
        let age = std::fs::metadata(&path).ok()?.modified().ok()?.elapsed().unwrap_or_default();
        (age <= max_age).then(|| std::fs::read_to_string(&path).ok().map(|t| Batteries::parse(&t))).flatten()
    }
}

/// Texto al pasar el ratón por el icono.
pub fn tip(name: &str, value: Option<Charge>) -> String {
    match value {
        Some(Charge { pct: 100, charging: true }) => format!("{name}: 100 %, ya está cargado"),
        Some(Charge { pct, charging: true }) => format!("{name}: {pct} %, cargando"),
        Some(c) if c.low() => format!("{name}: {} %, toca cargar", c.pct),
        Some(c) => format!("{name}: {} %", c.pct),
        None => format!("{name}: sin conexión"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sleeping_mouse_keeps_what_was_known_but_headsets_off_do_not() {
        let b = |m: Option<(u8, bool)>, h: Option<(u8, bool)>| Batteries { mouse: m.map(|(p, c)| Charge::new(p, c)), headset: h.map(|(p, c)| Charge::new(p, c)) };
        assert_eq!(b(None, None).or_known(b(Some((53, true)), Some((80, false)))), b(Some((53, false)), None));
        assert_eq!(b(Some((52, false)), None).or_known(b(Some((53, false)), None)), b(Some((52, false)), None));
    }

    #[test]
    fn goes_through_the_file_and_gets_old() {
        let dir = std::env::temp_dir().join(format!("nexo-bateria-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Batteries::load_fresh(&dir, Duration::from_secs(60)), None, "sin fichero");
        let b = Batteries { mouse: Some(Charge::new(82, true)), headset: Some(Charge::new(40, false)) };
        b.save(&dir).unwrap();
        assert_eq!(Batteries::load_fresh(&dir, Duration::from_secs(60)), Some(b));
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(Batteries::load_fresh(&dir, Duration::from_millis(5)), None, "viejo: Nexo está cerrado");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nonsense_is_no_battery() {
        assert_eq!(Batteries::parse("raton=300\ncascos=x"), Batteries::default());
        assert_eq!(Batteries::parse(""), Batteries::default());
    }

    #[test]
    fn goes_through_the_sensors() {
        for c in [Some(Charge::new(35, true)), Some(Charge::new(100, false)), None] {
            assert_eq!(Charge::from_sensors(&crate::Sensor::battery(c)), c);
        }
    }

    #[test]
    fn tips_say_it_plainly() {
        assert_eq!(tip("Ratón", Some(Charge::new(82, false))), "Ratón: 82 %");
        assert_eq!(tip("Cascos", Some(Charge::new(20, false))), "Cascos: 20 %, toca cargar");
        assert_eq!(tip("Cascos", Some(Charge::new(20, true))), "Cascos: 20 %, cargando");
        assert_eq!(tip("Cascos", Some(Charge::new(100, true))), "Cascos: 100 %, ya está cargado");
        assert_eq!(tip("Cascos", None), "Cascos: sin conexión");
    }
}
