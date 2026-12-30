//! Lógica de la ventana sin egui: vínculos de luces, perfiles y textos de estado.

use hub_core::battery::Charge;
use hub_core::{DeviceId, DeviceStatus, Lighting, Profile, ProfileStore, SettingValue};

const ALL: &str = "*";

/// Aviso que se muestra bajo un aparato, o `None` si está bien.
#[allow(dead_code)]
pub fn status_text(s: DeviceStatus) -> Option<String> {
    match s {
        DeviceStatus::Ok => None,
        DeviceStatus::Disconnected => Some("Desconectado".into()),
        DeviceStatus::Blocked(app) => Some(format!("Cierra {app} para controlar esto desde aquí")),
    }
}

fn active_mut(s: &mut ProfileStore) -> Option<&mut Profile> {
    let name = s.active.clone();
    s.profiles.iter_mut().find(|p| p.name == name)
}

/// Vinculado = sin luz propia en el perfil activo: sigue a «todos».
pub fn is_linked(s: &ProfileStore, id: &DeviceId) -> bool {
    s.active_profile().is_none_or(|p| !p.lighting.contains_key(id.as_str()) && !p.lighting.contains_key(id.as_str().split('/').next().unwrap_or_default()))
}

/// Reparte la luz propia de un aparato entre sus salidas (`aparato/salida`), para poder cambiarlas por separado.
pub fn spread(s: &mut ProfileStore, outputs: &[DeviceId]) {
    let Some(p) = active_mut(s) else { return };
    let mut whole = std::collections::BTreeSet::new();
    for id in outputs {
        let Some((dev, _)) = id.as_str().split_once('/') else { continue };
        if let Some(l) = p.lighting.get(dev).copied() {
            p.lighting.entry(id.0.clone()).or_insert(l);
            whole.insert(dev.to_string());
        }
    }
    p.lighting.retain(|k, _| !whole.contains(k));
}

/// Desvincular copia la luz actual a una entrada propia; vincular la borra.
pub fn set_linked(s: &mut ProfileStore, id: &DeviceId, linked: bool) {
    let current = s.lighting_for(id);
    let Some(p) = active_mut(s) else { return };
    if linked {
        p.lighting.remove(id.as_str());
    } else if let Some(l) = current {
        p.lighting.insert(id.0.clone(), l);
    }
}

/// Cambia la luz de `edited`. Si está vinculado cambia la de todos los vinculados.
/// Devuelve los aparatos de `all` a los que hay que enviar la luz nueva.
pub fn set_lighting(s: &mut ProfileStore, all: &[DeviceId], edited: &DeviceId, l: Lighting) -> Vec<DeviceId> {
    let l = l.clamped();
    if is_linked(s, edited) {
        if let Some(p) = active_mut(s) {
            p.lighting.insert(ALL.into(), l);
        }
        all.iter().filter(|d| is_linked(s, d)).cloned().collect()
    } else {
        if let Some(p) = active_mut(s) {
            p.lighting.insert(edited.0.clone(), l);
        }
        vec![edited.clone()]
    }
}

/// Edita la luz común («*») y devuelve los aparatos vinculados de `all`.
pub fn edit_all(s: &mut ProfileStore, all: &[DeviceId], l: Lighting) -> Vec<DeviceId> {
    if let Some(p) = active_mut(s) {
        p.lighting.insert(ALL.into(), l.clamped());
    }
    all.iter().filter(|d| is_linked(s, d)).cloned().collect()
}

/// Pone un aparato en color fijo sin tocar los demás: lo separa del común y le deja su color.
pub fn fixed_alone(s: &mut ProfileStore, id: &DeviceId) {
    set_linked(s, id, false);
    if let Some(l) = active_mut(s).and_then(|p| p.lighting.get_mut(id.as_str())) {
        l.effect = hub_core::Effect::Static;
        if l.brightness == 0 {
            l.brightness = 80;
        }
    }
}

/// «Todo igual»: una luz para todos y se vinculan todos.
#[cfg(test)]
pub fn todo_igual(s: &mut ProfileStore, l: Lighting) {
    if let Some(p) = active_mut(s) {
        p.lighting.clear();
        p.lighting.insert(ALL.into(), l.clamped());
    }
}

/// Borra un perfil (nunca el último). Si era el activo, pasa al primero.
pub fn delete_profile(s: &mut ProfileStore, name: &str) {
    if s.profiles.len() <= 1 {
        return;
    }
    s.profiles.retain(|p| p.name != name);
    if !s.profiles.iter().any(|p| p.name == s.active) {
        s.active = s.profiles[0].name.clone();
    }
}

/// Crea «Perfil N» copiando el activo y lo activa. Devuelve su nombre.
pub fn add_profile(s: &mut ProfileStore) -> String {
    let n = (s.profiles.len() + 1..)
        .map(|i| format!("Perfil {i}"))
        .find(|n| s.profiles.iter().all(|p| &p.name != n))
        .unwrap();
    let mut p = s.active_profile().cloned().unwrap_or_else(|| s.profiles[0].clone());
    p.name = n.clone();
    s.profiles.push(p);
    s.active = n.clone();
    n
}

/// Renombra si el nombre nuevo no está vacío ni repetido.
pub fn rename_profile(s: &mut ProfileStore, old: &str, new: &str) -> bool {
    let new = new.trim();
    if new.is_empty() || s.profiles.iter().any(|p| p.name == new) {
        return false;
    }
    let Some(p) = s.profiles.iter_mut().find(|p| p.name == old) else { return false };
    p.name = new.to_string();
    if s.active == old {
        s.active = new.to_string();
    }
    true
}

/// ¿Otro programa (el icono del reloj) ha guardado los perfiles desde la última vez que los vimos?
pub fn changed_outside(seen: Option<std::time::SystemTime>, now: Option<std::time::SystemTime>) -> bool {
    now.is_some() && now != seen
}

/// Valor que se enseña mientras el aparato aún no ha confirmado un ajuste recién elegido.
/// `None`: ya lo confirmó (o han pasado 4 s) y vuelve a mandar lo que diga el aparato.
pub fn keep_choice(device: &SettingValue, chosen: &SettingValue, age_s: f32) -> Option<SettingValue> {
    (device != chosen && age_s < 4.0).then(|| chosen.clone())
}

/// DPI escrito a mano: solo números, dentro del rango y ajustado al paso del ratón.
pub fn typed_dpi(text: &str, min: i64, max: i64, step: i64) -> Option<i64> {
    let n: i64 = text.trim().parse().ok()?;
    let n = n.clamp(min, max);
    let step = step.max(1);
    Some((min + ((n - min) as f64 / step as f64).round() as i64 * step).clamp(min, max))
}

/// Posición (0..1) del DPI en la barra. Es logarítmica: de 400 a 3200, que es donde se usa,
/// ocupa buena parte de la barra aunque el ratón llegue a decenas de miles.
pub fn dpi_to_pos(v: i64, min: i64, max: i64) -> f32 {
    if max <= min || min <= 0 {
        return 0.0;
    }
    (((v.clamp(min, max) as f32).ln() - (min as f32).ln()) / ((max as f32).ln() - (min as f32).ln())).clamp(0.0, 1.0)
}

/// DPI que corresponde a una posición (0..1) de la barra, ajustado al paso.
pub fn pos_to_dpi(k: f32, min: i64, max: i64, step: i64) -> i64 {
    if max <= min || min <= 0 {
        return min;
    }
    let v = ((min as f32).ln() + k.clamp(0.0, 1.0) * ((max as f32).ln() - (min as f32).ln())).exp();
    let step = step.max(1);
    (min + ((v - min as f32) / step as f32).round() as i64 * step).clamp(min, max)
}

/// Guarda `v` entre los DPI rápidos, o lo quita si ya estaba. Ordenados y como mucho seis.
pub fn toggle_preset(list: &mut Vec<i64>, v: i64) {
    if let Some(i) = list.iter().position(|&x| x == v) {
        list.remove(i);
    } else if list.len() < 6 {
        list.push(v);
        list.sort_unstable();
    }
}

/// Blanco de una tecla del teclado según los ajustes guardados del perfil: el suyo si lo tiene
/// (segundo valor: verdadero), y si no el general del teclado.
pub fn key_white(settings: Option<&std::collections::BTreeMap<String, SettingValue>>, led: u8) -> (hub_core::Rgb, bool) {
    let own = settings.and_then(|s| match s.get(&format!("key_{led}")) {
        Some(SettingValue::Choice(hex)) => hub_core::Rgb::from_hex(hex).ok(),
        _ => None,
    });
    let ch = |k: &str| match settings.and_then(|s| s.get(k)) {
        Some(SettingValue::Int(n)) => (*n).clamp(0, 255) as u8,
        _ => 255,
    };
    match own {
        Some(c) => (c, true),
        None => (hub_core::Rgb::new(ch("white_r"), ch("white_g"), ch("white_b")), false),
    }
}

/// Brillo de una tecla: el suyo si lo tiene (segundo valor: verdadero), y si no el del resto.
pub fn key_level(settings: Option<&std::collections::BTreeMap<String, SettingValue>>, led: u8) -> (u8, bool) {
    let get = |k: &str| match settings.and_then(|s| s.get(k)) {
        Some(SettingValue::Int(n)) => Some((*n).clamp(0, 100) as u8),
        _ => None,
    };
    match get(&format!("level_{led}")) {
        Some(n) => (n, true),
        None => (get("level_rest").unwrap_or(100), false),
    }
}

/// Posiciones de luz que tienen color o brillo propio en esos ajustes.
pub fn own_keys(settings: Option<&std::collections::BTreeMap<String, SettingValue>>) -> Vec<u8> {
    let mut v: Vec<u8> = settings
        .into_iter()
        .flatten()
        .filter(|(_, v)| !matches!(v, SettingValue::Choice(h) if h.is_empty()))
        .filter_map(|(k, _)| k.strip_prefix("key_").or_else(|| k.strip_prefix("level_"))?.parse().ok())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Sitio de un ajuste en su tarjeta: x y ancho en fracciones, y desde arriba.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub x: f32,
    pub w: f32,
    pub y: f32,
}

/// Coloca los ajustes: rojo, verde y azul van juntos en una fila; los demás, de dos en dos.
/// Devuelve el sitio de cada uno y el alto total.
pub fn settings_layout(keys: &[&str]) -> (Vec<Slot>, f32) {
    let (mut out, mut y, mut x, mut row) = (vec![], 0.0f32, 0.0f32, 0.0f32);
    for k in keys {
        let (w, h) = match *k {
            k if k.contains("white_") => (1.0 / 3.0, 52.0),
            "dpi" => (0.5, 88.0),
            "report_rate" => (0.5, 68.0),
            _ => (0.5, 52.0),
        };
        if x + w > 1.001 {
            (y, x, row) = (y + row, 0.0, 0.0);
        }
        out.push(Slot { x, w, y });
        x += w;
        row = row.max(h);
    }
    (out, y + row)
}

/// Lo que hace ahora una tecla o botón: `None` si no se ha cambiado.
pub fn target_of<'a>(remaps: &'a [hub_core::remap::Remap], from: &str) -> Option<&'a str> {
    remaps.iter().find(|r| r.from == from).map(|r| r.to.as_str())
}

/// Perfiles que caben en la barra lateral: en su orden, y con el activo siempre a la vista.
pub fn sidebar_profiles(names: &[String], active: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = names.iter().take(max.max(1)).cloned().collect();
    if !out.iter().any(|n| n == active) && names.iter().any(|n| n == active) {
        out.pop();
        out.push(active.to_string());
    }
    out
}

/// Cómo se lee un cambio de tecla: (tecla, lo que hace ahora).
pub fn remap_labels(r: &hub_core::remap::Remap) -> (String, String) {
    let name = |id: &str| hub_core::remap::by_id(id).map_or(id.to_string(), |k| k.label.to_string());
    (name(&r.from), if r.to.is_empty() { "Nada".into() } else { name(&r.to) })
}

/// Coloca botones de anchos `widths` en filas de `max_w` como mucho, con `gap` entre ellos.
/// Devuelve (fila, x) de cada uno.
pub fn flow(widths: &[f32], max_w: f32, gap: f32) -> Vec<(usize, f32)> {
    let (mut row, mut x) = (0, 0.0);
    widths
        .iter()
        .map(|w| {
            if x > 0.0 && x + w > max_w {
                row += 1;
                x = 0.0;
            }
            let at = (row, x);
            x += w + gap;
            at
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_uses_its_own_white_or_the_keyboard_one() {
        use hub_core::Rgb;
        let mut s = std::collections::BTreeMap::new();
        assert_eq!(key_white(None, 56), (Rgb::new(255, 255, 255), false));
        s.insert("white_r".to_string(), SettingValue::Int(154));
        assert_eq!(key_white(Some(&s), 56), (Rgb::new(154, 255, 255), false), "sin ajuste propio, el general");
        s.insert("key_56".to_string(), SettingValue::Choice("#64FFC8".into()));
        s.insert("key_57".to_string(), SettingValue::Choice("".into()));
        assert_eq!(key_white(Some(&s), 56), (Rgb::new(100, 255, 200), true));
        assert_eq!(key_white(Some(&s), 57), (Rgb::new(154, 255, 255), false), "vacío = quitado");
        assert_eq!(own_keys(Some(&s)), [56]);
        assert!(own_keys(None).is_empty());
    }

    #[test]
    fn settings_line_up_in_columns() {
        let (s, h) = settings_layout(&["white_r", "white_g", "white_b"]);
        assert_eq!(h, 52.0);
        assert!(s.iter().all(|s| s.y == 0.0 && s.w == 1.0 / 3.0), "los tres colores en la misma fila");
        assert_eq!(s.iter().map(|s| s.x).collect::<Vec<_>>(), [0.0, 1.0 / 3.0, 2.0 / 3.0]);
        let (s, h) = settings_layout(&["a_white_r", "a_white_g", "a_white_b", "b_white_r", "b_white_g", "b_white_b"]);
        assert_eq!((s[0].y, s[3].y, h), (0.0, 52.0, 104.0), "una fila por salida");
        let (s, h) = settings_layout(&["dpi", "report_rate"]);
        assert_eq!((s[0], s[1], h), (Slot { x: 0.0, w: 0.5, y: 0.0 }, Slot { x: 0.5, w: 0.5, y: 0.0 }, 88.0));
        assert_eq!(settings_layout(&[]).1, 0.0);
    }

    #[test]
    fn a_button_knows_what_it_does_now() {
        let l = [hub_core::remap::Remap { from: "Mouse4".into(), to: "VolumeUp".into() }, hub_core::remap::Remap { from: "Insert".into(), to: "".into() }];
        assert_eq!(target_of(&l, "Mouse4"), Some("VolumeUp"));
        assert_eq!(target_of(&l, "Insert"), Some(""), "nada también es un cambio");
        assert_eq!(target_of(&l, "Mouse5"), None);
    }

    #[test]
    fn the_sidebar_always_shows_the_active_profile() {
        let all: Vec<String> = ["Normal", "Jugando", "Apagado", "Noche"].map(String::from).to_vec();
        assert_eq!(sidebar_profiles(&all, "Normal", 6), all, "si caben, todos y en su orden");
        assert_eq!(sidebar_profiles(&all, "Jugando", 2), ["Normal", "Jugando"]);
        assert_eq!(sidebar_profiles(&all, "Noche", 2), ["Normal", "Noche"], "el activo ocupa el último sitio");
        assert_eq!(sidebar_profiles(&all, "Noche", 0), ["Noche"], "como mínimo, el activo");
    }

    #[test]
    fn a_key_uses_its_own_level_or_the_one_for_the_rest() {
        let mut s = std::collections::BTreeMap::new();
        assert_eq!(key_level(None, 56), (100, false));
        s.insert("level_rest".to_string(), SettingValue::Int(80));
        s.insert("level_56".to_string(), SettingValue::Int(100));
        s.insert("level_57".to_string(), SettingValue::Choice("".into()));
        s.insert("key_60".to_string(), SettingValue::Choice("#64FFC8".into()));
        s.insert("key_56".to_string(), SettingValue::Choice("#64FFC8".into()));
        assert_eq!(key_level(Some(&s), 56), (100, true));
        assert_eq!(key_level(Some(&s), 57), (80, false));
        assert_eq!(own_keys(Some(&s)), [56, 60], "cuenta las de color y las de brillo, sin repetir");
        s.remove("key_56");
        assert_eq!(own_keys(Some(&s)), [56, 60]);
    }

    #[test]
    fn remaps_read_in_plain_words() {
        let r = |a: &str, b: &str| hub_core::remap::Remap { from: a.into(), to: b.into() };
        assert_eq!(remap_labels(&r("CapsLock", "Escape")), ("Bloq Mayús".into(), "Esc".into()));
        assert_eq!(remap_labels(&r("Mouse4", "")), ("Ratón: lateral atrás".into(), "Nada".into()));
        assert_eq!(remap_labels(&r("Rara", "A")).0, "Rara", "una desconocida se enseña tal cual");
    }

    #[test]
    fn buttons_wrap_to_the_next_row() {
        assert_eq!(flow(&[40.0, 40.0, 40.0], 100.0, 10.0), [(0, 0.0), (0, 50.0), (1, 0.0)]);
        assert_eq!(flow(&[200.0, 10.0], 100.0, 10.0), [(0, 0.0), (1, 0.0)], "uno más ancho que la fila va solo");
    }

    #[test]
    fn dpi_bar_is_logarithmic_and_round_trips() {
        let (min, max) = (100, 44000);
        assert_eq!(dpi_to_pos(min, min, max), 0.0);
        assert_eq!(dpi_to_pos(max, min, max), 1.0);
        let p = dpi_to_pos(800, min, max);
        assert!((0.30..0.40).contains(&p), "800 cae hacia un tercio, no pegado al borde: {p}");
        for v in [400, 800, 1600, 3200, 26000] {
            assert_eq!(pos_to_dpi(dpi_to_pos(v, min, max), min, max, 50), v);
        }
        assert_eq!(pos_to_dpi(2.0, min, max, 50), max);
        assert_eq!(pos_to_dpi(-1.0, min, max, 50), min);
    }

    #[test]
    fn quick_dpis_are_added_sorted_and_removed() {
        let mut l = vec![400, 1600];
        toggle_preset(&mut l, 800);
        assert_eq!(l, [400, 800, 1600]);
        toggle_preset(&mut l, 400);
        assert_eq!(l, [800, 1600], "pulsar uno guardado lo quita");
        for v in [100, 200, 300, 500, 600] {
            toggle_preset(&mut l, v);
        }
        assert_eq!(l.len(), 6, "como mucho seis");
    }

    #[test]
    fn chosen_setting_is_shown_until_the_device_confirms() {
        let (old, new) = (SettingValue::Int(1600), SettingValue::Int(800));
        assert_eq!(keep_choice(&old, &new, 0.5), Some(new.clone()), "el aparato aún dice el viejo");
        assert_eq!(keep_choice(&new, &new, 0.5), None, "confirmado");
        assert_eq!(keep_choice(&old, &new, 4.5), None, "no contestó: manda el aparato");
    }

    #[test]
    fn dpi_can_be_typed() {
        assert_eq!(typed_dpi("800", 100, 32000, 50), Some(800));
        assert_eq!(typed_dpi(" 815 ", 100, 32000, 50), Some(800), "al paso más cercano");
        assert_eq!(typed_dpi("99999", 100, 32000, 50), Some(32000));
        assert_eq!(typed_dpi("5", 100, 32000, 50), Some(100));
        assert_eq!(typed_dpi("ochocientos", 100, 32000, 50), None);
        assert_eq!(typed_dpi("", 100, 32000, 50), None);
    }

    #[test]
    fn profiles_saved_by_the_tray_are_noticed() {
        use std::time::{Duration, SystemTime};
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        assert!(!changed_outside(Some(t), Some(t)));
        assert!(changed_outside(Some(t), Some(t + Duration::from_secs(1))));
        assert!(changed_outside(None, Some(t)), "no existía y ahora sí");
        assert!(!changed_outside(Some(t), None), "si no se puede leer, no se recarga");
    }
    use hub_core::{Effect, Rgb};

    fn l(hex: &str) -> Lighting {
        Lighting { effect: Effect::Static, color: Rgb::from_hex(hex).unwrap(), brightness: 80 }
    }
    fn id(s: &str) -> DeviceId {
        DeviceId(s.into())
    }

    #[test]
    fn status_text_blocked() {
        assert_eq!(
            status_text(DeviceStatus::Blocked("Logitech G HUB")).as_deref(),
            Some("Cierra Logitech G HUB para controlar esto desde aquí")
        );
        assert_eq!(status_text(DeviceStatus::Disconnected).as_deref(), Some("Desconectado"));
        assert_eq!(status_text(DeviceStatus::Ok), None);
    }

    #[test]
    fn todo_igual_writes_star() {
        let mut s = ProfileStore::default();
        set_linked(&mut s, &id("ds4"), false);
        todo_igual(&mut s, l("#FF0000"));
        let p = s.active_profile().unwrap();
        assert_eq!(p.lighting.keys().collect::<Vec<_>>(), ["*"]);
        assert_eq!(p.lighting["*"], l("#FF0000"));
    }

    #[test]
    fn fixing_one_device_leaves_the_rest_breathing() {
        let mut s = ProfileStore::default();
        let l = Lighting { effect: Effect::Breathing, color: Rgb::new(1, 2, 3), brightness: 60 };
        todo_igual(&mut s, l);
        fixed_alone(&mut s, &id("ozone-keyboard"));
        assert_eq!(s.lighting_for(&id("ozone-keyboard")), Some(Lighting { effect: Effect::Static, ..l }));
        assert_eq!(s.lighting_for(&id("board")), Some(l));
        // Apagado: se enciende, que si no no se vería lo pintado.
        todo_igual(&mut s, Lighting { effect: Effect::Off, brightness: 0, ..l });
        fixed_alone(&mut s, &id("ozone-keyboard"));
        assert_eq!(s.lighting_for(&id("ozone-keyboard")).map(|l| (l.effect, l.brightness)), Some((Effect::Static, 80)));
    }

    #[test]
    fn the_outputs_of_one_device_have_their_own_light() {
        let mut s = ProfileStore::default();
        let outs = [id("msi/a"), id("msi/b"), id("aio/a")];
        set_linked(&mut s, &id("msi"), false);
        set_lighting(&mut s, &[id("msi")], &id("msi"), l("#FF6A1A"));
        assert!(!is_linked(&s, &id("msi/a")) && is_linked(&s, &id("aio/a")), "heredan la del aparato");
        assert_eq!(s.lighting_for(&id("msi/a")), Some(l("#FF6A1A")));
        spread(&mut s, &outs);
        assert_eq!(set_lighting(&mut s, &outs, &id("msi/a"), l("#0000FF")), vec![id("msi/a")]);
        assert_eq!(s.lighting_for(&id("msi/b")), Some(l("#FF6A1A")), "la otra se queda como estaba");
        set_linked(&mut s, &id("msi/b"), true);
        assert!(is_linked(&s, &id("msi/b")) && !is_linked(&s, &id("msi/a")));
    }

    #[test]
    fn linked_device_edit_changes_all() {
        let mut s = ProfileStore::default();
        let all = [id("msi"), id("ds4"), id("gpu")];
        set_linked(&mut s, &id("ds4"), false);
        let targets = set_lighting(&mut s, &all, &id("msi"), l("#00FF00"));
        assert_eq!(targets, vec![id("msi"), id("gpu")], "el mando desvinculado no cambia");
        assert_eq!(s.lighting_for(&id("gpu")), Some(l("#00FF00")));
        assert_ne!(s.lighting_for(&id("ds4")), Some(l("#00FF00")));
        // Editar el desvinculado solo le cambia a él.
        let targets = set_lighting(&mut s, &all, &id("ds4"), l("#0000FF"));
        assert_eq!(targets, vec![id("ds4")]);
        assert_eq!(s.lighting_for(&id("msi")), Some(l("#00FF00")));
    }

    #[test]
    fn editing_all_skips_unlinked() {
        let mut s = ProfileStore::default();
        let all = [id("msi"), id("ds4")];
        set_linked(&mut s, &id("ds4"), false);
        let before = s.lighting_for(&id("ds4"));
        assert_eq!(edit_all(&mut s, &all, l("#123456")), vec![id("msi")]);
        assert_eq!(s.lighting_for(&id("msi")), Some(l("#123456")));
        assert_eq!(s.lighting_for(&id("ds4")), before);
    }

    #[test]
    fn unlinking_keeps_current_color_and_relinking_follows_all() {
        let mut s = ProfileStore::default();
        let before = s.lighting_for(&id("ds4"));
        set_linked(&mut s, &id("ds4"), false);
        assert!(!is_linked(&s, &id("ds4")));
        assert_eq!(s.lighting_for(&id("ds4")), before);
        set_lighting(&mut s, &[id("ds4")], &id("ds4"), l("#0000FF"));
        set_linked(&mut s, &id("ds4"), true);
        assert!(is_linked(&s, &id("ds4")));
        assert_eq!(s.lighting_for(&id("ds4")), before, "vuelve a seguir a todos");
    }

    #[test]
    fn delete_active_profile_switches_to_first() {
        let mut s = ProfileStore::default();
        s.active = "Jugando".into();
        delete_profile(&mut s, "Jugando");
        assert_eq!(s.active, "Normal");
        assert!(s.profiles.iter().all(|p| p.name != "Jugando"));
    }

    #[test]
    fn last_profile_cannot_be_deleted() {
        let mut s = ProfileStore::default();
        delete_profile(&mut s, "Normal");
        delete_profile(&mut s, "Jugando");
        delete_profile(&mut s, "Apagado");
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.active, s.profiles[0].name);
    }

    #[test]
    fn new_profile_copies_active_with_unique_name() {
        let mut s = ProfileStore::default();
        let a = add_profile(&mut s);
        let b = add_profile(&mut s);
        assert_eq!((a.as_str(), b.as_str()), ("Perfil 4", "Perfil 5"));
        assert_eq!(s.active, "Perfil 5");
        assert_eq!(s.active_profile().unwrap().lighting, s.profiles[0].lighting);
    }

    #[test]
    fn rename_rejects_empty_and_duplicates() {
        let mut s = ProfileStore::default();
        assert!(!rename_profile(&mut s, "Normal", "  "));
        assert!(!rename_profile(&mut s, "Normal", "Jugando"));
        assert!(rename_profile(&mut s, "Normal", "Tranquilo"));
        assert_eq!(s.active, "Tranquilo");
    }
}

/// Al pulsar la X: ¿se esconde junto al reloj o se cierra del todo?
pub fn hides_on_close(tray: bool, dry_run: bool, quitting: bool) -> bool {
    tray && !dry_run && !quitting
}

#[cfg(test)]
mod close_tests {
    #[test]
    fn closing_keeps_nexo_by_the_clock() {
        assert!(super::hides_on_close(true, false, false));
        assert!(!super::hides_on_close(true, false, true), "«Salir» en el icono");
        assert!(!super::hides_on_close(false, false, false), "sin icono no habría forma de volver");
        assert!(!super::hides_on_close(true, true, false), "la vista previa se cierra");
    }
}

/// Cómo se enseña una batería: cuánto se llena (0–1), si queda poca y el texto que la acompaña.
pub fn battery_look(value: Option<Charge>) -> (f32, bool, &'static str) {
    let note = match value {
        None => "Batería sin datos ahora",
        Some(Charge { pct: 100, charging: true }) => "Cargada, ya puedes desenchufar",
        Some(Charge { charging: true, .. }) => "Cargando",
        Some(c) if c.low() => "Batería baja, toca cargar",
        Some(_) => "Batería",
    };
    (value.map_or(0.0, |c| c.pct as f32 / 100.0), value.is_some_and(Charge::low), note)
}

#[cfg(test)]
mod battery_tests {
    use super::{battery_look, Charge};

    #[test]
    fn battery_warns_when_low_and_says_when_charging_or_unknown() {
        let look = |pct, on| battery_look(Some(Charge::new(pct, on)));
        assert_eq!(look(85, false), (0.85, false, "Batería"));
        assert_eq!(look(20, false), (0.2, true, "Batería baja, toca cargar"));
        assert_eq!(look(20, true), (0.2, false, "Cargando"), "ya está enchufado: no hay que avisar");
        assert_eq!(look(100, true), (1.0, false, "Cargada, ya puedes desenchufar"));
        assert_eq!(look(130, false).0, 1.0, "nunca se sale del dibujo");
        assert_eq!(battery_look(None), (0.0, false, "Batería sin datos ahora"));
    }
}
