//! Luces de la placa MSI MPG B550 GAMING PLUS (Mystic Light 185). Ver docs/protocolos/msi-mystic-185.md.

use crate::apps::MSI_CENTER;
use crate::conflict::{blocking_app, ProcessList, SystemProcesses};
use crate::transport::{open_hid, HidInfo, HidTransport};
use hub_core::{Device, DeviceError, DeviceId, DeviceStatus, Effect, Lighting, OfficialApp, Rgb, Setting, SettingOptions, SettingValue};
use std::time::Instant;

const REPORT_ID: u8 = 0x52;
const REPORT_LEN: usize = 185;
const SAVE_DATA: usize = 184;
/// J_RGB_1, J_RAINBOW_1, J_RAINBOW_2, ON_BOARD_LED_0.
const ZONE_OFFSETS: [usize; 4] = [1, 31, 42, 74];
const ONBOARD: usize = 74;
/// Rato durante el que el último informe enviado se da por bueno.
const FRESH: std::time::Duration = std::time::Duration::from_secs(2);
/// Blanco de fábrica de cada salida, en el orden de ZONE_OFFSETS: los valores que el usuario
/// ajustó a ojo en su equipo (JRGB1 no lo usa y conserva el anterior).
const WHITE_DEFAULT: [Rgb; 4] = [Rgb::new(179, 230, 255), Rgb::new(120, 176, 255), Rgb::new(73, 89, 252), Rgb::new(94, 215, 253)];

/// Salidas de luz de la placa, en el orden de ZONE_OFFSETS: (clave, nombre).
const OUTPUTS: [(&str, &str); 4] = [("jrgb1", "JRGB1"), ("jrainbow1", "JRAINBOW1"), ("jrainbow2", "JRAINBOW2"), ("board", "LED de la placa")];

const MODE_DISABLE: u8 = 0;
const MODE_STATIC: u8 = 1;
const MODE_BREATHING: u8 = 2;
const MODE_LIGHTNING: u8 = 5;
const MODE_MSI_RAINBOW: u8 = 9;
/// Una luz que cruza la tira. Solo lo hacen las salidas JRAINBOW.
const MODE_METEOR: u8 = 7;
const SPEED_MEDIUM: u8 = 1;
const SPEED_FAST: u8 = 2;
/// Los LED de la barra del soporte de la gráfica, contados con el usuario (30-12-2026).
const BAR_LEDS: u8 = 26;
const FLAG_SYNC_JRGB: u8 = 1 << 7;
const FLAG_CUSTOM_COLOR: u8 = 1 << 7;
const FLAG_SYNC_JPIPE: u8 = (1 << 4) | (1 << 5);

/// La luz de cada salida, en el orden de ZONE_OFFSETS.
type Zones = [Lighting; 4];

pub struct MsiMysticLight {
    transport: Box<dyn HidTransport>,
    procs: Box<dyn ProcessList + Send>,
    status: DeviceStatus,
    /// Blanco elegido para cada salida, en el orden de ZONE_OFFSETS.
    white: [Rgb; 4],
    /// Última luz pedida, para reenviarla al cambiar la corrección.
    last: Option<Zones>,
    /// Último informe enviado y cuándo.
    sent: Option<(Vec<u8>, Instant)>,
}

impl MsiMysticLight {
    pub fn new(transport: Box<dyn HidTransport>, procs: Box<dyn ProcessList + Send>) -> MsiMysticLight {
        let status = match blocking_app(&MSI_CENTER, procs.as_ref()) {
            Some(app) => DeviceStatus::Blocked(app),
            None => DeviceStatus::Ok,
        };
        MsiMysticLight { transport, procs, status, white: WHITE_DEFAULT, last: None, sent: None }
    }

    fn write_lighting(&mut self, l: &Zones) -> Result<(), DeviceError> {
        // Escrituras seguidas (animaciones): se parte del último informe enviado, sin releer.
        if let Some((report, at)) = &self.sent {
            if at.elapsed() < FRESH {
                let mut new = report.clone();
                apply_zones(&mut new, l, &self.white);
                let r = self.transport.send_feature(&new);
                self.sent = r.is_ok().then(|| (new, Instant::now()));
                return r;
            }
        }
        let old = self.transport.get_feature(REPORT_ID, REPORT_LEN)?;
        if old.len() != REPORT_LEN || old[0] != REPORT_ID {
            return Err(DeviceError::UnexpectedResponse(format!(
                "informe de {} bytes con id {:#04x}, se esperaban {REPORT_LEN} con id {REPORT_ID:#04x}",
                old.len(),
                old.first().copied().unwrap_or(0)
            )));
        }
        let mut new = old.clone();
        apply_zones(&mut new, l, &self.white);
        let mut first = old;
        first[SAVE_DATA] = 0;
        self.transport.send_feature(&first)?;
        self.transport.send_feature(&new)?;
        self.sent = Some((new, Instant::now()));
        Ok(())
    }
}

/// Cambia la parte blanca del color por `white` (el blanco elegido para esa salida);
/// los colores puros no cambian.
pub fn corrected(c: Rgb, white: Rgb) -> Rgb {
    let w = c.r.min(c.g).min(c.b) as f32;
    let s = |v: u8, wp: u8| (v as f32 - w * (255 - wp) as f32 / 255.0).round() as u8;
    Rgb::new(s(c.r, white.r), s(c.g, white.g), s(c.b, white.b))
}

/// Como `corrected`, pero también en las mezclas de dos colores: si en el blanco hubo que bajar el rojo, en el
/// rosa sobra igual. El blanco y los colores puros quedan como en `corrected`.
pub fn balanced(c: Rgb, white: Rgb) -> Rgb {
    let (v, w) = ([c.r, c.g, c.b].map(f32::from), [white.r, white.g, white.b].map(f32::from));
    let mut by = [0, 1, 2];
    by.sort_by(|a, b| v[*a].total_cmp(&v[*b]));
    let [lo, mid, hi] = by;
    // La parte blanca, la parte de dos colores (el más flojo de los dos, entero) y lo que queda, puro.
    let pair = w[mid].max(w[hi]).max(1.0);
    let mut out = [0.0; 3];
    out[lo] = v[lo] * w[lo] / 255.0;
    out[mid] = v[lo] * w[mid] / 255.0 + (v[mid] - v[lo]) * w[mid] / pair;
    out[hi] = v[lo] * w[hi] / 255.0 + (v[mid] - v[lo]) * w[hi] / pair + v[hi] - v[mid];
    let [r, g, b] = out.map(|x| x.round() as u8);
    Rgb::new(r, g, b)
}

/// Cambia solo los bytes de las cuatro zonas del informe.
fn apply_zones(report: &mut [u8], zones: &Zones, white: &[Rgb; 4]) {
    let mut rainbow_all = true;
    for ((o, w), l) in ZONE_OFFSETS.into_iter().zip(white).zip(zones) {
        let l = l.clamped();
        let (mode, rainbow) = match l.effect.native() {
            Effect::Static => (MODE_STATIC, false),
            Effect::Breathing => (MODE_BREATHING, false),
            Effect::Off => (MODE_DISABLE, false),
            _ => (MODE_MSI_RAINBOW, true),
        };
        rainbow_all &= mode > MODE_LIGHTNING;
        let level = ((l.brightness as u16 + 5) / 10).min(10) as u8;
        // Las luces de la propia placa dan un rojo tan fuerte que el rosa y el violeta se veían rojos.
        let c = if o == ONBOARD { balanced(l.color, *w) } else { corrected(l.color, *w) };
        report[o] = mode;
        report[o + 1..o + 4].copy_from_slice(&[c.r, c.g, c.b]);
        report[o + 4] = ((level << 2) & 0x7C) | (SPEED_MEDIUM & 0x03);
        report[o + 5..o + 8].copy_from_slice(&[c.r, c.g, c.b]);
        report[o + 8] = if rainbow { report[o + 8] & !FLAG_CUSTOM_COLOR } else { report[o + 8] | FLAG_CUSTOM_COLOR };
        report[o + 9] = 0;
    }
    // Solo van enlazadas si todas llevan el arcoíris del chip; si no, cada una con lo suyo.
    if rainbow_all {
        report[ONBOARD + 4] |= FLAG_SYNC_JRGB;
        report[ONBOARD + 8] |= FLAG_SYNC_JPIPE;
    } else {
        report[ONBOARD + 4] &= !FLAG_SYNC_JRGB;
        report[ONBOARD + 8] &= !FLAG_SYNC_JPIPE;
    }
    report[SAVE_DATA] = 0;
}

impl Device for MsiMysticLight {
    fn id(&self) -> DeviceId {
        DeviceId("msi-mystic-7c56".into())
    }
    fn name(&self) -> String {
        "Placa MSI B550 Gaming Plus".into()
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    fn lighting_effects(&self) -> &'static [Effect] {
        &[Effect::Static, Effect::Breathing, Effect::ColorCycle, Effect::Off]
    }
    fn fast_lighting(&self) -> bool {
        true
    }
    fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
        self.set_zones(&[*l; 4])
    }
    fn zones(&self) -> &'static [&'static str] {
        &["jrgb1", "jrainbow1", "jrainbow2", "board"]
    }
    fn set_zones(&mut self, l: &[Lighting]) -> Result<(), DeviceError> {
        let l: &Zones = l.try_into().map_err(|_| DeviceError::Unsupported)?;
        if let Some(app) = blocking_app(&MSI_CENTER, self.procs.as_ref()) {
            self.status = DeviceStatus::Blocked(app);
            return Err(DeviceError::OfficialAppRunning(app));
        }
        self.last = Some(*l);
        let r = self.write_lighting(l);
        self.status = match &r {
            Err(DeviceError::Disconnected) | Err(DeviceError::Io(_)) => DeviceStatus::Disconnected,
            _ => DeviceStatus::Ok,
        };
        r
    }
    fn sweep(&mut self, zone: usize, l: &[Lighting]) -> Result<(), DeviceError> {
        let o = *ZONE_OFFSETS.get(zone).filter(|_| zone == 1 || zone == 2).ok_or(DeviceError::Unsupported)?;
        // Primero esa salida apagada, y con el mismo informe de partida, la orden de cruzarla.
        let mut dark = l.to_vec();
        dark.get_mut(zone).ok_or(DeviceError::Unsupported)?.color = Rgb::new(0, 0, 0);
        self.set_zones(&dark)?;
        let lit: &Zones = l.try_into().map_err(|_| DeviceError::Unsupported)?;
        let Some((base, at)) = &mut self.sent else { return Err(DeviceError::Unsupported) };
        let mut new = base.clone();
        apply_zones(&mut new, lit, &self.white);
        new[o] = MODE_METEOR;
        new[o + 4] = (new[o + 4] & !0x03) | SPEED_FAST;
        new[o + 10] = BAR_LEDS;
        new[SAVE_DATA] = 0;
        // `sent` se queda con el informe sin movimiento y sigue valiendo al acabar: de ahí parte el siguiente.
        *at += std::time::Duration::from_secs_f64(hub_core::anim::SWEEP_S);
        self.transport.send_feature(&new)
    }
    fn settings(&mut self) -> Vec<Setting> {
        let mut out = Vec::new();
        for ((key, name), w) in OUTPUTS.iter().zip(self.white) {
            for (ch, what, v) in [("r", "rojo", w.r), ("g", "verde", w.g), ("b", "azul", w.b)] {
                out.push(Setting {
                    key: format!("{key}_white_{ch}"),
                    label: format!("Blanco de {name} · {what}"),
                    value: SettingValue::Int(v as i64),
                    options: SettingOptions::Range { min: 0, max: 255, step: 1 },
                });
            }
        }
        out
    }
    fn apply_setting(&mut self, key: &str, v: &SettingValue) -> Result<(), DeviceError> {
        let output = |k: &str| OUTPUTS.iter().position(|(o, _)| *o == k);
        if let Some((i, ch)) = key.rsplit_once("_white_").and_then(|(o, ch)| Some((output(o)?, ch))) {
            let SettingValue::Int(n) = v else { return Err(DeviceError::Unsupported) };
            let n = (*n).clamp(0, 255) as u8;
            match ch {
                "r" => self.white[i].r = n,
                "g" => self.white[i].g = n,
                "b" => self.white[i].b = n,
                _ => return Err(DeviceError::Unsupported),
            }
        } else if let Some(i) = key.strip_suffix("_white").and_then(output) {
            // Elegido con el selector de color de una versión anterior.
            let SettingValue::Choice(hex) = v else { return Err(DeviceError::Unsupported) };
            self.white[i] = Rgb::from_hex(hex).map_err(|_| DeviceError::Unsupported)?;
        } else {
            // Ajustes más antiguos todavía: se ignoran.
            let old = key.starts_with("white") || key.ends_with("_r") || key.ends_with("_g");
            return if old { Ok(()) } else { Err(DeviceError::Unsupported) };
        }
        match self.last {
            Some(l) => self.set_zones(&l),
            None => Ok(()),
        }
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        Some(&MSI_CENTER)
    }
}

/// Busca la interfaz de Mystic Light (1462:7C56, página 0x0001, uso 0x0000).
pub fn detect_msi(infos: &[HidInfo], dry_run: bool) -> Option<MsiMysticLight> {
    let info = infos.iter().find(|i| i.vid == 0x1462 && i.pid == 0x7C56 && i.usage_page == 0x0001 && i.usage == 0x0000)?;
    let t = open_hid(info, dry_run).ok()?;
    Some(MsiMysticLight::new(t, Box::new(SystemProcesses)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conflict::ProcessList;
    use crate::transport::FakeTransport;
    use hub_core::{Device, DeviceError, Effect, Lighting, Rgb, SettingValue, SettingOptions};

    struct Procs(Vec<&'static str>);
    impl ProcessList for Procs {
        fn running(&self) -> Vec<String> {
            self.0.iter().map(|s| s.to_string()).collect()
        }
    }

    fn sample_report() -> Vec<u8> {
        let mut r: Vec<u8> = (0..185u32).map(|i| (i * 7 % 251) as u8).collect();
        r[0] = 0x52;
        r[184] = 0;
        r
    }

    fn device(report: Option<Vec<u8>>, procs: Vec<&'static str>) -> (MsiMysticLight, FakeTransport) {
        let fake = FakeTransport::default();
        if let Some(r) = report {
            fake.handle().lock().unwrap().feature_reports.insert(0x52, r);
        }
        (MsiMysticLight::new(Box::new(fake.clone()), Box::new(Procs(procs))), fake)
    }

    const ZONES: [(usize, usize); 4] = [(1, 10), (31, 10), (42, 10), (74, 10)];

    fn in_zone(i: usize) -> bool {
        ZONES.iter().any(|(o, n)| i >= *o && i < o + n)
    }

    #[test]
    fn static_color_changes_only_zone_bytes() {
        let orig = sample_report();
        let (mut d, fake) = device(Some(orig.clone()), vec![]);
        d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0, 0xFF, 0), brightness: 100 }).unwrap();
        let sent = fake.handle().lock().unwrap().features_sent.clone();
        assert_eq!(sent.len(), 2, "primero el estado viejo y luego el nuevo");
        assert_eq!(sent[0], orig);
        let new = &sent[1];
        assert_eq!(new.len(), 185);
        for i in 0..185 {
            if !in_zone(i) {
                assert_eq!(new[i], orig[i], "byte {i} fuera de zona cambiado");
            }
        }
        for (o, _) in ZONES {
            assert_eq!(new[o], 1, "efecto STATIC");
            assert_eq!(&new[o + 1..o + 4], &[0, 0xFF, 0]);
            assert_eq!(new[o + 4] & 0x7F, (10 << 2) | 1, "brillo 10, velocidad media");
            assert_eq!(new[o + 8] & 0x80, 0x80, "color propio");
            assert_eq!(new[o + 9], 0);
        }
        assert_eq!(new[184], 0, "nunca guardar en flash");
    }

    #[test]
    fn mixed_colours_on_the_board_lose_the_red_that_white_loses() {
        let w = WHITE_DEFAULT[3];
        for c in [Rgb::new(255, 0, 0), Rgb::new(0, 255, 0), Rgb::new(0, 0, 255), Rgb::new(255, 255, 255), Rgb::new(0, 0, 0), Rgb::new(80, 80, 80)] {
            assert_eq!(balanced(c, w), corrected(c, w), "{c:?}");
        }
        let pink = balanced(Rgb::new(255, 0, 160), w);
        assert!(pink.r < 170 && pink.g == 0 && pink.b == 160, "{pink:?}");
        let violet = balanced(Rgb::new(128, 0, 255), w);
        assert!(violet.r < 64 && violet.b == 255, "{violet:?}");
        // Sin saltos: de un color al de al lado cambia poco.
        for r in 0..255u8 {
            let (a, b) = (balanced(Rgb::new(r, 60, 160), w), balanced(Rgb::new(r + 1, 60, 160), w));
            assert!(a.r.abs_diff(b.r) <= 2 && a.g.abs_diff(b.g) <= 2 && a.b.abs_diff(b.b) <= 2, "{r}");
        }
        // Las demás salidas siguen como estaban.
        let (mut d, fake) = device(Some(sample_report()), vec![]);
        d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(255, 0, 160), brightness: 100 }).unwrap();
        let sent = fake.handle().lock().unwrap().features_sent.last().unwrap().clone();
        assert_eq!((&sent[32..35], &sent[43..46]), (&[255, 0, 160][..], &[255, 0, 160][..]));
        assert_eq!(&sent[75..78], &[pink.r, 0, 160]);
    }

    #[test]
    fn each_output_can_have_its_own_colour_without_saving() {
        let orig = sample_report();
        let (mut d, fake) = device(Some(orig.clone()), vec![]);
        let of = |r, g, b| Lighting { effect: Effect::Static, color: Rgb::new(r, g, b), brightness: 100 };
        d.set_zones(&[of(255, 0, 0), of(0, 255, 0), of(0, 0, 255), of(255, 170, 0)]).unwrap();
        let sent = fake.handle().lock().unwrap().features_sent.clone();
        let new = sent.last().unwrap();
        let y = balanced(Rgb::new(255, 170, 0), WHITE_DEFAULT[3]);
        for (o, c) in [(1, [255, 0, 0]), (31, [0, 255, 0]), (42, [0, 0, 255]), (74, [y.r, y.g, y.b])] {
            assert_eq!((new[o], &new[o + 1..o + 4]), (1, &c[..]));
        }
        assert!((0..185).filter(|i| !in_zone(*i)).all(|i| new[i] == orig[i]), "nada fuera de las cuatro salidas");
        assert_eq!(new[184], 0, "nunca guardar en flash");
        assert_eq!(d.set_zones(&[of(1, 1, 1)]), Err(DeviceError::Unsupported));
        let (mut busy, f) = device(Some(orig), vec!["MSI.CentralServer.exe"]);
        assert!(busy.set_zones(&[of(1, 1, 1); 4]).is_err());
        assert!(f.handle().lock().unwrap().features_sent.is_empty(), "con su programa abierto no se toca");
    }

    #[test]
    fn the_light_crosses_one_output_and_the_next_order_leaves_no_trace() {
        let orig = sample_report();
        let (mut d, fake) = device(Some(orig.clone()), vec![]);
        let of = |r, g, b| Lighting { effect: Effect::Static, color: Rgb::new(r, g, b), brightness: 100 };
        let l = [of(0, 0, 0), of(0, 255, 0), of(255, 0, 0), of(0, 0, 0)];
        d.sweep(1, &l).unwrap();
        d.set_zones(&l).unwrap();
        let sent = fake.handle().lock().unwrap().features_sent.clone();
        let (go, after) = (&sent[sent.len() - 2], &sent[sent.len() - 1]);
        assert_eq!((go[31], &go[32..35], go[35] & 0x03, go[41]), (7, &[0, 255, 0][..], 2, 26));
        assert_eq!((go[42], &go[43..46]), (1, &[255, 0, 0][..]), "la otra salida, quieta");
        assert_eq!((after[31], after[41]), (1, orig[41]), "el número de LED vuelve a ser el de antes");
        assert!(sent.iter().all(|r| r[184] == 0), "nunca guardar en flash");
        for z in [0, 3, 9] {
            assert_eq!(d.sweep(z, &l), Err(DeviceError::Unsupported));
        }
        assert_eq!(fake.handle().lock().unwrap().features_sent.len(), sent.len());
        let (mut busy, f) = device(Some(orig), vec!["MSI Center.exe"]);
        assert!(busy.sweep(1, &l).is_err() && f.handle().lock().unwrap().features_sent.is_empty());
    }

    #[test]
    fn white_becomes_the_chosen_colour_and_pure_colours_stay() {
        let w = Rgb::new(255, 255, 255);
        let ice = Rgb::new(153, 230, 255);
        assert_eq!(corrected(w, w), w, "con blanco puro no toca nada");
        assert_eq!(corrected(w, ice), ice, "el blanco sale del color elegido");
        assert_eq!(corrected(Rgb::new(255, 0, 0), ice), Rgb::new(255, 0, 0), "los colores puros no cambian");
        assert_eq!(corrected(Rgb::new(200, 100, 50), Rgb::new(127, 255, 255)), Rgb::new(175, 100, 50), "solo la parte blanca");
    }

    #[test]
    fn each_output_has_three_bars_for_its_white() {
        let (mut d, fake) = device(Some(sample_report()), vec![]);
        let keys: Vec<String> = d.settings().iter().map(|s| s.key.clone()).collect();
        assert_eq!(keys.len(), 12);
        assert_eq!(&keys[..4], ["jrgb1_white_r", "jrgb1_white_g", "jrgb1_white_b", "jrainbow1_white_r"]);
        assert_eq!(d.settings()[0].label, "Blanco de JRGB1 · rojo");
        let vals: Vec<SettingValue> = d.settings()[..3].iter().map(|s| s.value.clone()).collect();
        assert_eq!(vals, [SettingValue::Int(0xB3), SettingValue::Int(0xE6), SettingValue::Int(0xFF)], "de fábrica, blanco algo frío");
        assert!(d.settings().iter().all(|s| s.options == SettingOptions::Range { min: 0, max: 255, step: 1 }));
        let white = Lighting { effect: Effect::Static, color: Rgb::new(255, 255, 255), brightness: 100 };
        d.set_lighting(&white).unwrap();
        d.apply_setting("jrainbow1_white_r", &SettingValue::Int(0x99)).unwrap();
        assert_eq!(d.settings()[3].value, SettingValue::Int(0x99));
        let s = fake.handle().lock().unwrap().features_sent.clone();
        assert_eq!(s.len(), 3, "al cambiarlo se vuelve a mandar la luz");
        let new = s.last().unwrap();
        assert_eq!(&new[32..35], &[0x99, 176, 255], "solo cambia esa salida");
        assert_eq!(&new[36..39], &[0x99, 176, 255]);
        // El resto, con el blanco que el usuario ajustó a ojo para cada salida (29-12-2026).
        for (o, w) in [(1, [179, 230, 255]), (42, [73, 89, 252]), (74, [94, 215, 253])] {
            assert_eq!(&new[o + 1..o + 4], &w);
        }
        assert_eq!(new[184], 0);
        for old in ["white", "white_jrgb1", "board_r", "jrgb1_g"] {
            assert!(d.apply_setting(old, &SettingValue::Int(50)).is_ok(), "los ajustes antiguos se ignoran sin error");
        }
        d.apply_setting("board_white", &SettingValue::Choice("#102030".into())).unwrap();
        assert_eq!(d.settings()[9].value, SettingValue::Int(0x10), "lo elegido con el selector se conserva");
        assert!(d.apply_setting("board_white_x", &SettingValue::Int(1)).is_err());
    }

    #[test]
    fn brightness_and_off() {
        let (mut d, fake) = device(Some(sample_report()), vec![]);
        d.set_lighting(&Lighting { effect: Effect::Breathing, color: Rgb::new(1, 2, 3), brightness: 50 }).unwrap();
        d.set_lighting(&Lighting { effect: Effect::Off, color: Rgb::new(1, 2, 3), brightness: 50 }).unwrap();
        let s = fake.handle().lock().unwrap().features_sent.clone();
        assert_eq!(s.len(), 3, "seguidas: la segunda no relee ni repite el estado viejo");
        assert_eq!(s[1][1], 2);
        assert_eq!((s[1][1 + 4] >> 2) & 0x1F, 5);
        assert_eq!(s[2][1], 0);
        assert_eq!(s[2][184], 0);
    }

    #[test]
    fn color_cycle_uses_rainbow_and_syncs_onboard() {
        let (mut d, fake) = device(Some(sample_report()), vec![]);
        d.set_lighting(&Lighting { effect: Effect::ColorCycle, color: Rgb::new(1, 2, 3), brightness: 100 }).unwrap();
        let new = fake.handle().lock().unwrap().features_sent[1].clone();
        assert_eq!(new[31], 9);
        assert_eq!(new[31 + 8] & 0x80, 0, "arcoíris: sin color propio");
        assert_eq!(new[74 + 4] & 0x80, 0x80, "placa sincronizada con JRGB");
        assert_eq!(new[74 + 8] & 0x30, 0x30);
    }

    #[test]
    fn refuses_unexpected_report() {
        let mut short = sample_report();
        short.truncate(162);
        let (mut d, fake) = device(Some(short), vec![]);
        let r = d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0, 0, 0), brightness: 10 });
        assert!(matches!(r, Err(DeviceError::UnexpectedResponse(_))));
        let mut wrong_id = sample_report();
        wrong_id[0] = 0x53;
        let (mut d2, fake2) = device(Some(wrong_id), vec![]);
        assert!(d2.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0, 0, 0), brightness: 10 }).is_err());
        assert!(fake.handle().lock().unwrap().features_sent.is_empty());
        assert!(fake2.handle().lock().unwrap().features_sent.is_empty());
    }

    #[test]
    fn blocked_status_visible_before_any_write() {
        let (d, _f) = device(Some(sample_report()), vec!["MSI.CentralServer.exe"]);
        assert_eq!(d.status(), hub_core::DeviceStatus::Blocked("MSI Center"));
    }

    #[test]
    fn blocked_when_msi_center_running() {
        let (mut d, fake) = device(Some(sample_report()), vec!["MSI Center.exe"]);
        let r = d.set_lighting(&Lighting { effect: Effect::Static, color: Rgb::new(0, 0, 0), brightness: 10 });
        assert_eq!(r, Err(DeviceError::OfficialAppRunning("MSI Center")));
        assert!(fake.handle().lock().unwrap().features_sent.is_empty());
        assert_eq!(d.status(), hub_core::DeviceStatus::Blocked("MSI Center"));
    }
}
