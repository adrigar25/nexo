//! Mapa del teclado Ozone (español, sin numérico) y lo pintado en cada tecla.

use hub_core::{Rgb, SettingValue};
use std::collections::{BTreeMap, BTreeSet};

/// Tamaño del mapa, en anchos de una tecla normal.
pub const SIZE: (f32, f32) = (18.25, 6.35);

/// Una tecla: posición de luz y rectángulo, en anchos de tecla.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cap {
    pub led: u8,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn caps() -> Vec<Cap> {
    let mut out = Vec::with_capacity(88);
    // Cada tramo: fila, x inicial y teclas (luz, ancho) seguidas.
    let mut run = |y: f32, mut x: f32, keys: &[(u8, f32)]| {
        for (led, w) in keys {
            out.push(Cap { led: *led, x, y, w: *w, h: if *led == 85 { 2.0 } else { 1.0 } });
            x += w;
        }
    };
    let ones = |r: std::ops::RangeInclusive<u8>| r.map(|l| (l, 1.0)).collect::<Vec<_>>();
    run(0.0, 0.0, &[(1, 1.0)]);
    run(0.0, 2.0, &ones(2..=5));
    run(0.0, 6.5, &ones(6..=9));
    run(0.0, 11.0, &ones(10..=13));
    run(0.0, 15.25, &[(112, 1.0), (113, 1.0), (115, 1.0)]);
    run(1.35, 0.0, &ones(19..=31));
    run(1.35, 13.0, &[(103, 2.0)]);
    run(1.35, 15.25, &ones(116..=118));
    run(2.35, 0.0, &[(37, 1.5)]);
    run(2.35, 1.5, &ones(38..=49));
    run(2.35, 13.75, &[(85, 1.25)]);
    run(2.35, 15.25, &ones(119..=121));
    run(3.35, 0.0, &[(55, 1.75)]);
    run(3.35, 1.75, &ones(56..=66));
    run(3.35, 12.75, &[(110, 1.0)]);
    run(4.35, 0.0, &[(73, 1.25), (111, 1.0)]);
    run(4.35, 2.25, &ones(74..=80));
    run(4.35, 9.25, &[(81, 1.0), (82, 1.0), (83, 1.0), (84, 2.75)]);
    run(4.35, 16.25, &[(101, 1.0)]);
    run(5.35, 0.0, &[(91, 1.25), (92, 1.25), (93, 1.25), (94, 6.25), (95, 1.25), (96, 1.25), (97, 1.25), (98, 1.25)]);
    run(5.35, 15.25, &[(99, 1.0), (100, 1.0), (102, 1.0)]);
    out
}

/// Nombre corto, para que quepa en la tecla.
pub fn label(led: u8) -> &'static str {
    match led {
        112 => "Impr",
        113 => "Despl",
        103 => "Retroceso",
        116 => "Ins",
        117 => "Inicio",
        118 => "RePág",
        121 => "AvPág",
        55 => "Mayús",
        73 | 84 => "Shift",
        91 | 98 => "Ctrl",
        92 => "Win",
        94 => "",
        97 => "Menú",
        99 => "←",
        100 => "↓",
        101 => "↑",
        102 => "→",
        _ => hub_devices::ozone::LED_KEYS.iter().find(|k| k.1 == led).map_or("", |k| k.2),
    }
}

/// Grupos que se eligen de un toque.
pub const GROUPS: [(&str, &[u8]); 6] = [
    ("WASD", &[39, 56, 57, 58]),
    ("Flechas", &[99, 100, 101, 102]),
    ("Letras", &[38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 74, 75, 76, 77, 78, 79, 80, 110]),
    ("Números", &[20, 21, 22, 23, 24, 25, 26, 27, 28, 29]),
    ("F1–F12", &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]),
    ("Espacio", &[94]),
];

/// Id de `remap` de la tecla del mapa. Fn no se puede cambiar: no avisa a Windows.
pub fn remap_id(led: u8) -> Option<&'static str> {
    let vk = hub_devices::ozone::LED_KEYS.iter().find(|k| k.1 == led)?.0;
    hub_core::remap::by_vk(vk).map(|k| k.id)
}

type Settings = BTreeMap<String, SettingValue>;

/// Teclas pintadas en esos ajustes.
pub fn painted(s: Option<&Settings>) -> BTreeMap<u8, Rgb> {
    s.into_iter()
        .flatten()
        .filter_map(|(k, v)| {
            let led = k.strip_prefix("color_")?.parse().ok()?;
            let SettingValue::Choice(hex) = v else { return None };
            Some((led, Rgb::from_hex(hex).ok()?))
        })
        .collect()
}

/// Pinta (o, con `None`, deja sin color propio) esas teclas en los ajustes guardados.
pub fn paint(s: &mut Settings, leds: &BTreeSet<u8>, c: Option<Rgb>) {
    for led in leds {
        let key = format!("color_{led}");
        match c {
            Some(c) => s.insert(key, SettingValue::Choice(c.to_hex())),
            None => s.remove(&key),
        };
    }
}

/// La orden que manda todas las teclas pintadas de una vez.
pub fn order(s: Option<&Settings>) -> SettingValue {
    let all: Vec<String> = painted(s).iter().map(|(k, c)| format!("{k}={}", c.to_hex())).collect();
    SettingValue::Choice(all.join(" "))
}

/// Teclas que toca el rectángulo que va de `a` a `b` (en anchos de tecla).
pub fn inside(a: (f32, f32), b: (f32, f32)) -> BTreeSet<u8> {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    caps().iter().filter(|k| k.x < x1 && k.x + k.w > x0 && k.y < y1 && k.y + k.h > y0).map(|k| k.led).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_on_the_map_once_and_none_overlap() {
        let c = caps();
        let leds: BTreeSet<u8> = c.iter().map(|k| k.led).collect();
        let real: BTreeSet<u8> = hub_devices::ozone::LED_KEYS.iter().map(|k| k.1).collect();
        assert_eq!((c.len(), &leds), (88, &real));
        for (i, a) in c.iter().enumerate() {
            assert!(a.x >= 0.0 && a.x + a.w <= SIZE.0 + 0.001 && a.y + a.h <= SIZE.1 + 0.001, "{a:?}");
            for b in &c[i + 1..] {
                let over = a.x + a.w > b.x + 0.001 && b.x + b.w > a.x + 0.001 && a.y + a.h > b.y + 0.001 && b.y + b.h > a.y + 0.001;
                assert!(!over, "{a:?} pisa {b:?}");
            }
        }
        assert!(GROUPS.iter().all(|g| g.1.iter().all(|l| real.contains(l))));
    }

    #[test]
    fn every_key_but_fn_can_be_remapped() {
        assert_eq!(remap_id(55), Some("CapsLock"));
        assert_eq!(remap_id(65), Some("Oem3"), "la ñ");
        assert_eq!(remap_id(96), None, "Fn");
        assert_eq!(caps().iter().filter(|k| remap_id(k.led).is_none()).count(), 1);
    }

    #[test]
    fn painting_a_group_and_clearing_it() {
        let mut s = Settings::from([("key_56".to_string(), SettingValue::Choice("#64FFFF".into())), ("white_r".to_string(), SettingValue::Int(154))]);
        let before = s.clone();
        paint(&mut s, &[56, 57].into(), Some(Rgb::new(255, 0, 0)));
        paint(&mut s, &[57].into(), Some(Rgb::new(0, 0, 255)));
        assert_eq!(painted(Some(&s)), BTreeMap::from([(56, Rgb::new(255, 0, 0)), (57, Rgb::new(0, 0, 255))]));
        assert_eq!(order(Some(&s)), SettingValue::Choice("56=#FF0000 57=#0000FF".into()));
        paint(&mut s, &[56, 57].into(), None);
        assert_eq!(s, before, "la corrección de cada tecla no se toca");
        assert_eq!(order(None), SettingValue::Choice(String::new()));
    }

    #[test]
    fn dragging_picks_the_keys_it_touches() {
        // Desde el centro de la Q al centro de la D, en cualquier sentido.
        let (q, d) = ((2.0, 2.85), (4.25, 3.85));
        let want: BTreeSet<u8> = [38, 39, 40, 56, 57, 58].into();
        assert_eq!(inside(q, d), want);
        assert_eq!(inside(d, q), want);
        assert!(inside((1.3, 0.5), (1.6, 0.6)).is_empty(), "el hueco tras Esc");
    }
}
