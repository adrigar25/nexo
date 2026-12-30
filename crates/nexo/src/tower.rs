//! Qué salida de luz alimenta cada pieza de la torre, y en qué orden la recorren los efectos.

use crate::art::Part;
use crate::pc3d::Led;
use hub_core::config::AppConfig;
use hub_core::Rgb;
use std::collections::BTreeMap;

const BOARD: &str = "msi-mystic-7c56";
const LEDS: &str = "msi-mystic-7c56/board";
const PUMP: &str = "lianli-galahad2/pump";
const FANS: &str = "lianli-galahad2/fans";
/// Respuesta «no la controla Nexo».
pub const FREE: &str = "ninguna";

/// Piezas cuyo cable no se puede saber sin mirar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    FrontTop,
    FrontBottom,
    Radiator,
    Holder,
}

impl Piece {
    pub const ALL: [Piece; 4] = [Piece::FrontTop, Piece::FrontBottom, Piece::Radiator, Piece::Holder];

    pub fn id(self) -> &'static str {
        match self {
            Piece::FrontTop => "delante-arriba",
            Piece::FrontBottom => "delante-abajo",
            Piece::Radiator => "radiador",
            Piece::Holder => "soporte",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Piece::FrontTop => "Delantero de arriba",
            Piece::FrontBottom => "Delantero de abajo",
            Piece::Radiator => "Los tres del radiador",
            Piece::Holder => "Soporte de la gráfica",
        }
    }

    pub fn of(led: Led) -> Option<Piece> {
        Some(match led {
            Led::FrontTop => Piece::FrontTop,
            Led::FrontBottom => Piece::FrontBottom,
            Led::Top1 | Led::Top2 | Led::Top3 => Piece::Radiator,
            Led::Holder => Piece::Holder,
            _ => return None,
        })
    }

    /// Centro, mirando la torre por el cristal: (hacia delante, hacia arriba), en milímetros.
    fn spot(self) -> (f32, f32) {
        match self {
            Piece::FrontTop => (486.0, 358.0),
            Piece::FrontBottom => (486.0, 157.0),
            Piece::Radiator => (260.0, 424.0),
            Piece::Holder => (170.0, 180.0),
        }
    }
}

/// Una salida de luz y el color con el que se enciende en la prueba.
pub struct Output {
    pub key: &'static str,
    pub name: &'static str,
    pub color: Rgb,
}

/// Las cuatro de la placa van en el orden en que las espera el aparato.
pub const OUTPUTS: [Output; 5] = [
    Output { key: "msi-mystic-7c56/jrgb1", name: "JRGB1", color: Rgb::new(255, 0, 0) },
    Output { key: "msi-mystic-7c56/jrainbow1", name: "JRAINBOW1", color: Rgb::new(0, 255, 0) },
    Output { key: "msi-mystic-7c56/jrainbow2", name: "JRAINBOW2", color: Rgb::new(0, 0, 255) },
    Output { key: "msi-mystic-7c56/board", name: "Luz de la placa", color: Rgb::new(255, 170, 0) },
    Output { key: "lianli-galahad2/fans", name: "Refrigeración", color: Rgb::new(255, 0, 170) },
];

pub fn output(key: &str) -> Option<&'static Output> {
    OUTPUTS.iter().find(|o| o.key == key)
}

/// Prueba en marcha: la salida contestada para cada pieza (índice en `OUTPUTS`, o su longitud si ninguna).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wiring {
    pub answers: [Option<usize>; Piece::ALL.len()],
    /// Pieza de la fila señalada con el ratón.
    pub focus: Option<Piece>,
}

impl Wiring {
    pub fn done(&self) -> bool {
        self.answers.iter().all(Option::is_some)
    }

    pub fn map(&self) -> BTreeMap<String, String> {
        Piece::ALL.iter().zip(self.answers).filter_map(|(p, a)| Some((p.id().to_string(), OUTPUTS.get(a?).map_or(FREE, |o| o.key).to_string()))).collect()
    }
}

/// Salida que manda en una luz; `None` si no la controla Nexo. Sin la prueba hecha,
/// los ventiladores de la caja y el soporte se suponen en la placa.
pub fn key_of(cfg: &AppConfig, led: Led) -> Option<&str> {
    let known = Piece::of(led).and_then(|p| cfg.tower.get(p.id())).map(String::as_str);
    match known {
        Some(FREE) => None,
        Some(k) => Some(k),
        None => Some(match led {
            Led::Pump => "lianli-galahad2/pump",
            Led::Top1 | Led::Top2 | Led::Top3 => "lianli-galahad2/fans",
            Led::Board if !cfg.tower.is_empty() => "msi-mystic-7c56/board",
            Led::Ram1 | Led::Ram2 => "ram",
            Led::GpuLogo | Led::GpuFans => "gpu-gigabyte-rgb",
            _ => BOARD,
        }),
    }
}

/// Aparato al que pertenece una salida.
pub fn part_of(key: &str) -> Option<Part> {
    let id = key.split('/').next()?;
    Part::ALL.into_iter().find(|p| p.device_id() == id)
}

/// Algo que se ilumina por su cuenta y se elige en Iluminación.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub part: Part,
    /// Salida del aparato que lo alimenta; `None` si el aparato es una sola luz.
    pub zone: Option<&'static str>,
    pub name: String,
    pub pic: Pic,
}

/// Imagen con la que se enseña.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pic {
    /// La foto del aparato.
    Photo,
    Front,
    Radiator,
    Pump,
    Holder,
}

/// Salidas con luz propia de un aparato. Las de la placa no se separan hasta saber qué alimenta cada una.
pub fn zones(cfg: &AppConfig, part: Part) -> Vec<&'static str> {
    match part {
        Part::Aio => vec![PUMP, FANS],
        Part::Board if !cfg.tower.is_empty() => OUTPUTS[..4].iter().map(|o| o.key).collect(),
        _ => vec![],
    }
}

/// La salida que representa al aparato: las luces de la propia placa y la bomba.
pub fn main_zone(cfg: &AppConfig, part: Part) -> Option<&'static str> {
    zones(cfg, part).into_iter().find(|z| [LEDS, PUMP].contains(z))
}

/// Lo que se puede elegir en Iluminación, con el nombre de lo que de verdad enciende cada salida.
pub fn slots(cfg: &AppConfig) -> Vec<Slot> {
    let mut out = vec![];
    for part in Part::LIT {
        let zones = zones(cfg, part);
        if zones.is_empty() {
            out.push(Slot { part, zone: None, name: String::new(), pic: Pic::Photo });
        }
        for z in zones {
            let fed = |p: Piece| cfg.tower.get(p.id()).map_or(p == Piece::Radiator && z == FANS, |k| k == z);
            let mut names = vec![];
            match z {
                LEDS => names.push("Placa"),
                PUMP => names.push("Bomba"),
                _ => {}
            }
            match (fed(Piece::FrontTop), fed(Piece::FrontBottom)) {
                (true, true) => names.push("Delanteros"),
                (true, false) => names.push("Delantero arriba"),
                (false, true) => names.push("Delantero abajo"),
                _ => {}
            }
            names.extend([(Piece::Radiator, "Radiador"), (Piece::Holder, "Soporte")].into_iter().filter(|(p, _)| fed(*p)).map(|n| n.1));
            // Un conector sin nada enchufado no sale.
            if !names.is_empty() {
                let pic = match names[0] {
                    "Placa" => Pic::Photo,
                    "Bomba" => Pic::Pump,
                    "Radiador" => Pic::Radiator,
                    "Soporte" => Pic::Holder,
                    _ => Pic::Front,
                };
                out.push(Slot { part, zone: Some(z), name: names.join(" y "), pic });
            }
        }
    }
    out
}

/// Parte del ciclo que dura el paseo de delante atrás; el resto es la pausa antes de volver a empezar.
const SWEEP: f32 = 0.95;

/// Puesto en el paseo de delante atrás. Va siempre a la pieza de al lado: los delanteros, el techo,
/// la memoria, la bomba y la gráfica a la vez, y el soporte al final. Por el fondo a secas se mezclarían las de una misma columna.
fn step(p: Piece) -> f32 {
    match p {
        Piece::FrontBottom => 0.0,
        Piece::FrontTop => 1.0,
        Piece::Radiator => 2.0,
        Piece::Holder => 6.0,
    }
}

/// Turno (0–1) de cada aparato o salida en los efectos que viajan: 0 es la primera pieza.
pub fn places(cfg: &AppConfig) -> BTreeMap<String, f32> {
    // Clave, puesto de delante atrás y sitio en la torre.
    let mut spots: Vec<(&str, f32, (f32, f32))> = vec![("ram", 3.0, (217.0, 325.0)), ("lianli-galahad2/pump", 4.0, (141.0, 324.0)), ("gpu-gigabyte-rgb", 4.0, (158.0, 210.0))];
    let known = !cfg.tower.is_empty();
    // Lo que no alimenta ninguna pieza de la torre va en el sitio de la propia placa.
    spots.push(if known { (BOARD, 4.0, (210.0, 190.0)) } else { (BOARD, 0.0, (486.0, 245.0)) });
    for o in &OUTPUTS {
        let fed: Vec<Piece> = Piece::ALL
            .into_iter()
            .filter(|p| match cfg.tower.get(p.id()) {
                Some(k) => k == o.key,
                None => *p == Piece::Radiator && o.key == FANS,
            })
            .collect();
        if !fed.is_empty() {
            let mean = |f: &dyn Fn(Piece) -> f32| fed.iter().map(|p| f(*p)).sum::<f32>() / fed.len() as f32;
            spots.push((o.key, mean(&|p| step(p)), (mean(&|p| p.spot().0), mean(&|p| p.spot().1))));
        }
    }
    let turn = |s: &(&str, f32, (f32, f32))| if cfg.tower_circle { -(s.2.1 - 280.0).atan2(s.2.0 - 250.0) } else { s.1 };
    spots.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
    // Lo que va a la par comparte turno; en círculo cada pieza tiene el suyo.
    let mut order: Vec<Vec<&str>> = vec![];
    let mut last = f32::NAN;
    for s in &spots {
        match order.last_mut() {
            Some(o) if turn(s) == last => o.push(s.0),
            _ => order.push(vec![s.0]),
        }
        last = turn(s);
    }
    let desk = ["govee-strip", "ds4"];
    // Lo de la mesa se enciende a la vez, como última parada.
    if !cfg.tower_circle {
        order.push(vec![desk[0]]);
    }
    // En círculo la última enlaza con la primera; de delante atrás hay una pausa.
    let span = if cfg.tower_circle { 1.0 } else { SWEEP } / order.len() as f32;
    let desk_at = if cfg.tower_circle { 0.0 } else { span * (order.len() - 1) as f32 };
    let mut out: BTreeMap<String, f32> = order.into_iter().enumerate().flat_map(|(i, o)| o.into_iter().map(move |k| (k.to_string(), i as f32 * span))).collect();
    for d in desk {
        out.insert(d.into(), desk_at);
    }
    out
}

/// Salida que alimenta solo la barra de la gráfica: la luz puede recorrerla de punta a punta.
pub fn bar(cfg: &AppConfig) -> Option<&'static str> {
    let k = cfg.tower.get(Piece::Holder.id())?;
    let alone = Piece::ALL.iter().filter(|p| cfg.tower.get(p.id()) == Some(k)).count() == 1;
    OUTPUTS.iter().map(|o| o.key).find(|o| o == k && alone && o.contains("/jrainbow"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wired() -> AppConfig {
        // Delanteros en JRAINBOW1, radiador en la refrigeración y soporte aparte.
        let w = Wiring { answers: [Some(1), Some(1), Some(4), Some(5)], focus: None };
        AppConfig { tower: w.map(), ..Default::default() }
    }

    /// Claves en el orden en que las alcanza el efecto.
    fn order(cfg: &AppConfig) -> Vec<String> {
        let mut v: Vec<(String, f32)> = places(cfg).into_iter().collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v.into_iter().map(|a| a.0).collect()
    }

    #[test]
    fn the_wave_goes_front_fans_then_ram_then_card_and_the_desk_last() {
        let o = order(&wired());
        let at = |k: &str| o.iter().position(|x| x == k).unwrap();
        assert_eq!(o[0], "msi-mystic-7c56/jrainbow1");
        assert!(at("lianli-galahad2/fans") < at("ram") && at("ram") < at("lianli-galahad2/pump") && at("ram") < at("gpu-gigabyte-rgb"));
        assert!(at("gpu-gigabyte-rgb") < at("govee-strip"));
        // Tal como está cableado este PC.
        let w = Wiring { answers: [Some(2), Some(2), Some(4), Some(1)], focus: None };
        let o = order(&AppConfig { tower: w.map(), ..Default::default() });
        let bar_of = |a| bar(&AppConfig { tower: Wiring { answers: a, focus: None }.map(), ..Default::default() });
        assert_eq!(bar_of([Some(2), Some(2), Some(4), Some(1)]), Some("msi-mystic-7c56/jrainbow1"));
        assert_eq!(bar_of([Some(1), Some(1), Some(4), Some(1)]), None, "compartida con los delanteros");
        assert_eq!(bar(&AppConfig::default()), None);
        assert_eq!(o, ["msi-mystic-7c56/jrainbow2", FANS, "ram", "gpu-gigabyte-rgb", PUMP, BOARD, "msi-mystic-7c56/jrainbow1", "ds4", "govee-strip"]);
        let p = places(&AppConfig { tower: w.map(), ..Default::default() });
        assert!(p[PUMP] == p["gpu-gigabyte-rgb"] && p[PUMP] == p[BOARD], "la bomba, la gráfica y la placa, a la vez");
        assert!(p[PUMP] < p["msi-mystic-7c56/jrainbow1"], "y después el soporte");
    }

    #[test]
    fn the_circle_goes_round_through_top_front_and_bottom() {
        let o = order(&AppConfig { tower_circle: true, ..wired() });
        let at = |k: &str| o.iter().position(|x| x == k).unwrap();
        assert!(at("lianli-galahad2/pump") < at("lianli-galahad2/fans"));
        assert!(at("lianli-galahad2/fans") < at("msi-mystic-7c56/jrainbow1") && at("msi-mystic-7c56/jrainbow1") < at("gpu-gigabyte-rgb"));
    }

    #[test]
    fn what_shares_a_connector_is_one_choice_and_the_rest_are_apart() {
        let names = |cfg: &AppConfig| slots(cfg).into_iter().filter(|s| s.zone.is_some()).map(|s| (s.name, s.zone.unwrap())).collect::<Vec<_>>();
        // Lo que salió en la prueba de este PC.
        let w = Wiring { answers: [Some(2), Some(2), Some(4), Some(1)], focus: None };
        let cfg = AppConfig { tower: w.map(), ..Default::default() };
        let own = |v: &[(&str, &'static str)]| v.iter().map(|(n, z)| (n.to_string(), *z)).collect::<Vec<_>>();
        assert_eq!(names(&cfg), own(&[("Soporte", "msi-mystic-7c56/jrainbow1"), ("Delanteros", "msi-mystic-7c56/jrainbow2"), ("Placa", LEDS), ("Bomba", PUMP), ("Radiador", FANS)]));
        assert_eq!(main_zone(&cfg, Part::Board), Some(LEDS));
        // Sin la prueba, la placa sigue siendo una.
        assert_eq!(names(&AppConfig::default()), own(&[("Bomba", PUMP), ("Radiador", FANS)]));
        assert_eq!(slots(&AppConfig::default()).len(), Part::LIT.len() + 1);
    }

    #[test]
    fn a_piece_nexo_does_not_control_has_no_output() {
        let cfg = wired();
        assert_eq!(key_of(&cfg, Led::Holder), None);
        assert_eq!(key_of(&cfg, Led::FrontBottom), Some("msi-mystic-7c56/jrainbow1"));
        assert_eq!(key_of(&AppConfig::default(), Led::Holder), Some(BOARD), "sin la prueba, se supone en la placa");
        assert!(OUTPUTS.iter().all(|o| part_of(o.key).is_some()));
    }
}
