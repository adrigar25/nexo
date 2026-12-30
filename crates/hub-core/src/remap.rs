//! Reasignación de teclas y botones del ratón, por software: Nexo ve la pulsación en Windows,
//! la retiene y manda otra. No se escribe nada en el teclado ni en el ratón.

use serde::{Deserialize, Serialize};

/// Una tecla o botón. `vk` es el código de tecla virtual de Windows (los botones del ratón
/// también tienen uno); `id` es lo que se guarda en disco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub id: &'static str,
    pub label: &'static str,
    pub vk: u16,
}

/// Destino «no hace nada».
pub const NONE: u16 = 0;

/// Un cambio: al pulsar `from` sale `to` (ids de `Key`; `to` vacío = no hace nada).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remap {
    pub from: String,
    pub to: String,
}

/// Qué hacer con una pulsación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// No es cosa nuestra: sigue su camino.
    Pass,
    /// Se retiene y no sale nada.
    Swallow,
    /// Se retiene y sale esta otra.
    Send(u16),
}

const LETTERS: [&str; 26] = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z"];
const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
const FKEYS: [&str; 24] = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
];
const NUMPAD: [(&str, &str); 10] = [
    ("Num0", "Num 0"), ("Num1", "Num 1"), ("Num2", "Num 2"), ("Num3", "Num 3"), ("Num4", "Num 4"),
    ("Num5", "Num 5"), ("Num6", "Num 6"), ("Num7", "Num 7"), ("Num8", "Num 8"), ("Num9", "Num 9"),
];
/// (id, nombre, código). Sin los clics izquierdo y derecho: cambiarlos te dejaría sin ratón.
const OTHERS: [(&str, &str, u16); 56] = [
    ("MouseMiddle", "Ratón: rueda (clic)", 0x04),
    ("Mouse4", "Ratón: lateral atrás", 0x05),
    ("Mouse5", "Ratón: lateral adelante", 0x06),
    ("Backspace", "Retroceso", 0x08),
    ("Tab", "Tab", 0x09),
    ("Enter", "Intro", 0x0D),
    ("Pause", "Pausa", 0x13),
    ("CapsLock", "Bloq Mayús", 0x14),
    ("Escape", "Esc", 0x1B),
    ("Space", "Espacio", 0x20),
    ("PageUp", "Re Pág", 0x21),
    ("PageDown", "Av Pág", 0x22),
    ("End", "Fin", 0x23),
    ("Home", "Inicio", 0x24),
    ("Left", "Flecha izquierda", 0x25),
    ("Up", "Flecha arriba", 0x26),
    ("Right", "Flecha derecha", 0x27),
    ("Down", "Flecha abajo", 0x28),
    ("PrintScreen", "Impr Pant", 0x2C),
    ("Insert", "Insert", 0x2D),
    ("Delete", "Supr", 0x2E),
    ("LWin", "Windows izquierda", 0x5B),
    ("RWin", "Windows derecha", 0x5C),
    ("Menu", "Menú", 0x5D),
    ("NumMultiply", "Num *", 0x6A),
    ("NumAdd", "Num +", 0x6B),
    ("NumSubtract", "Num -", 0x6D),
    ("NumDecimal", "Num ,", 0x6E),
    ("NumDivide", "Num /", 0x6F),
    ("NumLock", "Bloq Num", 0x90),
    ("ScrollLock", "Bloq Despl", 0x91),
    ("LShift", "Mayús izquierda", 0xA0),
    ("RShift", "Mayús derecha", 0xA1),
    ("LCtrl", "Ctrl izquierda", 0xA2),
    ("RCtrl", "Ctrl derecha", 0xA3),
    ("LAlt", "Alt", 0xA4),
    ("RAlt", "Alt Gr", 0xA5),
    ("VolumeMute", "Silenciar", 0xAD),
    ("VolumeDown", "Bajar volumen", 0xAE),
    ("VolumeUp", "Subir volumen", 0xAF),
    ("NextTrack", "Canción siguiente", 0xB0),
    ("PrevTrack", "Canción anterior", 0xB1),
    ("Stop", "Parar música", 0xB2),
    ("PlayPause", "Reproducir / pausa", 0xB3),
    ("Oem1", "Tecla ` ^", 0xBA),
    ("OemPlus", "Tecla + *", 0xBB),
    ("OemComma", "Tecla , ;", 0xBC),
    ("OemMinus", "Tecla - _", 0xBD),
    ("OemPeriod", "Tecla . :", 0xBE),
    ("Oem2", "Tecla ç", 0xBF),
    ("Oem3", "Tecla ñ", 0xC0),
    ("Oem4", "Tecla ' ?", 0xDB),
    ("Oem5", "Tecla º ª", 0xDC),
    ("Oem6", "Tecla ¡ ¿", 0xDD),
    ("Oem7", "Tecla ´ ¨", 0xDE),
    ("Oem102", "Tecla < >", 0xE2),
];

pub fn keys() -> &'static [Key] {
    static ALL: std::sync::OnceLock<Vec<Key>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = Vec::new();
        v.extend(LETTERS.iter().enumerate().map(|(i, s)| Key { id: s, label: s, vk: 0x41 + i as u16 }));
        v.extend(DIGITS.iter().enumerate().map(|(i, s)| Key { id: s, label: s, vk: 0x30 + i as u16 }));
        v.extend(FKEYS.iter().enumerate().map(|(i, s)| Key { id: s, label: s, vk: 0x70 + i as u16 }));
        v.extend(NUMPAD.iter().enumerate().map(|(i, (id, label))| Key { id, label, vk: 0x60 + i as u16 }));
        v.extend(OTHERS.iter().map(|&(id, label, vk)| Key { id, label, vk }));
        v
    })
}

pub fn by_id(id: &str) -> Option<Key> {
    keys().iter().copied().find(|k| k.id == id)
}

pub fn by_vk(vk: u16) -> Option<Key> {
    keys().iter().copied().find(|k| k.vk == vk)
}

/// Teclas que Windows marca como «extendidas» al mandarlas (si no, salen las del teclado numérico).
pub fn extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xA3 | 0xA5 | 0xAD..=0xB3)
}

/// La tabla que usa el gancho: pares de códigos, ya sin entradas desconocidas.
pub fn table(remaps: &[Remap]) -> Vec<(u16, u16)> {
    remaps
        .iter()
        .filter_map(|r| {
            let to = if r.to.is_empty() { NONE } else { by_id(&r.to)?.vk };
            Some((by_id(&r.from)?.vk, to))
        })
        .collect()
}

/// `injected`: la pulsación la ha generado un programa (nosotros incluidos), no el aparato.
pub fn decide(table: &[(u16, u16)], vk: u16, injected: bool) -> Action {
    if injected {
        return Action::Pass;
    }
    match table.iter().find(|(from, _)| *from == vk) {
        None => Action::Pass,
        Some((_, NONE)) => Action::Swallow,
        Some((_, to)) => Action::Send(*to),
    }
}

/// Pone o cambia el destino de `from`. Devuelve falso si no tiene sentido (misma tecla, o ids
/// desconocidos) y no cambia nada.
pub fn set(remaps: &mut Vec<Remap>, from: &str, to: &str) -> bool {
    if from == to || by_id(from).is_none() || !(to.is_empty() || by_id(to).is_some()) {
        return false;
    }
    remaps.retain(|r| r.from != from);
    remaps.push(Remap { from: from.into(), to: to.into() });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(from: &str, to: &str) -> Remap {
        Remap { from: from.into(), to: to.into() }
    }

    #[test]
    fn the_key_list_has_no_repeats_and_covers_the_basics() {
        let ks = keys();
        for (i, a) in ks.iter().enumerate() {
            for b in &ks[i + 1..] {
                assert!(a.id != b.id && a.vk != b.vk && a.label != b.label, "{a:?} / {b:?}");
            }
        }
        for (id, vk) in [("A", 0x41), ("0", 0x30), ("F13", 0x7C), ("CapsLock", 0x14), ("Escape", 0x1B), ("Mouse4", 0x05), ("Mouse5", 0x06), ("MouseMiddle", 0x04), ("VolumeUp", 0xAF), ("PlayPause", 0xB3), ("LWin", 0x5B)] {
            assert_eq!(by_id(id).map(|k| k.vk), Some(vk), "{id}");
        }
        assert!(by_id("MouseLeft").is_none() && by_vk(0x01).is_none(), "el clic izquierdo no se puede cambiar: te dejaría sin ratón");
        assert!(by_vk(0x02).is_none(), "ni el derecho");
    }

    #[test]
    fn arrows_and_friends_are_extended_keys() {
        for id in ["Left", "Up", "Insert", "Delete", "Home", "End", "PageUp", "PageDown", "RCtrl", "RAlt", "LWin", "RWin", "Menu", "NumDivide", "PrintScreen", "NumLock", "VolumeUp", "PlayPause"] {
            assert!(extended(by_id(id).unwrap().vk), "{id}");
        }
        for id in ["A", "Num4", "LCtrl", "LAlt", "Space", "Enter", "CapsLock", "F5"] {
            assert!(!extended(by_id(id).unwrap().vk), "{id}");
        }
    }

    #[test]
    fn decides_what_to_do_with_a_press() {
        let t = table(&[r("CapsLock", "Escape"), r("Mouse4", "VolumeUp"), r("Insert", ""), r("NoExiste", "A"), r("A", "NoExiste")]);
        assert_eq!(t, [(0x14, 0x1B), (0x05, 0xAF), (0x2D, NONE)], "las desconocidas se descartan");
        assert_eq!(decide(&t, 0x14, false), Action::Send(0x1B));
        assert_eq!(decide(&t, 0x05, false), Action::Send(0xAF));
        assert_eq!(decide(&t, 0x2D, false), Action::Swallow);
        assert_eq!(decide(&t, 0x41, false), Action::Pass);
        assert_eq!(decide(&t, 0x14, true), Action::Pass, "lo que mandamos nosotros no se vuelve a cambiar");
    }

    #[test]
    fn a_key_has_one_target_and_can_be_set_to_nothing() {
        let mut l = vec![];
        assert!(set(&mut l, "CapsLock", "Escape"));
        assert!(set(&mut l, "CapsLock", "LCtrl"));
        assert_eq!(l, [r("CapsLock", "LCtrl")], "cambiar el destino no duplica");
        assert!(set(&mut l, "Insert", ""));
        assert_eq!(l.len(), 2);
        assert!(!set(&mut l, "A", "A"), "a sí misma no");
        assert!(!set(&mut l, "NoExiste", "A") && !set(&mut l, "A", "NoExiste") && !set(&mut l, "", "A"));
        assert_eq!(l.len(), 2);
    }
}
