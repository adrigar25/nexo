//! Colores, efectos y ajuste de luces.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Color RGB de 8 bits por canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("color no válido: «{0}» (usa el formato #RRGGBB)")]
pub struct ColorError(pub String);

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    /// Acepta `#RRGGBB` y `RRGGBB`, sin distinguir mayúsculas.
    pub fn from_hex(s: &str) -> Result<Rgb, ColorError> {
        let h = s.trim().strip_prefix('#').unwrap_or(s.trim());
        if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(ColorError(s.to_string()));
        }
        let ch = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| ColorError(s.to_string()));
        Ok(Rgb { r: ch(0)?, g: ch(2)?, b: ch(4)? })
    }

    /// `"#RRGGBB"` en mayúsculas.
    pub fn to_hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Rgb, D::Error> {
        let s = String::deserialize(d)?;
        Rgb::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

/// Efectos básicos que entiende el panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Static,
    Breathing,
    ColorCycle,
    /// Dos latidos y una pausa, en el color elegido.
    Heartbeat,
    /// Parpadeo suave de vela, en el color elegido.
    Candle,
    /// Arcoíris que pasa de un aparato al siguiente.
    Wave,
    /// Verdes, azules y violetas que van y vienen despacio.
    Aurora,
    /// Llamas: rojos y naranjas que suben y bajan.
    Fire,
    /// Azules y turquesas que pasan de un aparato a otro.
    Ocean,
    /// Naranjas, rosas y violetas, muy despacio.
    Sunset,
    /// Rosa, violeta y cian.
    Neon,
    /// Un destello del color elegido que recorre los aparatos.
    Chase,
    /// Brillos sueltos sobre el color elegido.
    Stars,
    /// Noche azul con algún relámpago.
    Storm,
    /// Colores vivos, distintos en cada aparato.
    Party,
    Off,
}

impl Effect {
    pub const ALL: &'static [Effect] = &[
        Effect::Static, Effect::Breathing, Effect::ColorCycle, Effect::Heartbeat, Effect::Candle, Effect::Wave, Effect::Aurora, Effect::Fire, Effect::Ocean,
        Effect::Sunset, Effect::Neon, Effect::Chase, Effect::Stars, Effect::Storm, Effect::Party, Effect::Off,
    ];

    /// El efecto de fábrica más parecido, para los aparatos que se animan solos.
    pub fn native(self) -> Effect {
        match self {
            Effect::Heartbeat | Effect::Candle | Effect::Chase | Effect::Stars => Effect::Breathing,
            Effect::Wave | Effect::Aurora | Effect::Fire | Effect::Ocean | Effect::Sunset | Effect::Neon | Effect::Storm | Effect::Party => Effect::ColorCycle,
            e => e,
        }
    }

    /// ¿Llega a cada aparato en un momento distinto?
    pub fn travels(self) -> bool {
        matches!(self, Effect::Wave | Effect::Fire | Effect::Ocean | Effect::Neon | Effect::Chase | Effect::Stars | Effect::Party)
    }

    /// Nombre con el que se guarda.
    pub fn id(self) -> &'static str {
        match self {
            Effect::Static => "static",
            Effect::Breathing => "breathing",
            Effect::ColorCycle => "color_cycle",
            Effect::Heartbeat => "heartbeat",
            Effect::Candle => "candle",
            Effect::Wave => "wave",
            Effect::Aurora => "aurora",
            Effect::Fire => "fire",
            Effect::Ocean => "ocean",
            Effect::Sunset => "sunset",
            Effect::Neon => "neon",
            Effect::Chase => "chase",
            Effect::Stars => "stars",
            Effect::Storm => "storm",
            Effect::Party => "party",
            Effect::Off => "off",
        }
    }
}

/// Cómo debe lucir un aparato. `brightness` va de 0 a 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lighting {
    pub effect: Effect,
    pub color: Rgb,
    #[serde(deserialize_with = "brightness_from_int")]
    pub brightness: u8,
}

impl Lighting {
    /// Devuelve una copia con el brillo recortado a 100.
    pub fn clamped(self) -> Lighting {
        Lighting { brightness: self.brightness.min(100), ..self }
    }
}

fn brightness_from_int<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let v = i64::deserialize(d)?;
    Ok(v.clamp(0, 100) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        assert_eq!(Rgb::from_hex("#ff6a1a").unwrap().to_hex(), "#FF6A1A");
        assert_eq!(Rgb::from_hex("00aaff").unwrap(), Rgb { r: 0, g: 0xAA, b: 0xFF });
    }

    #[test]
    fn hex_invalid() {
        assert!(Rgb::from_hex("#zzz").is_err());
        assert!(Rgb::from_hex("#12345").is_err());
        assert!(Rgb::from_hex("").is_err());
    }

    #[test]
    fn brightness_clamped() {
        let l = Lighting { effect: Effect::Static, color: Rgb { r: 1, g: 2, b: 3 }, brightness: 250 };
        assert_eq!(l.clamped().brightness, 100);
    }
}
