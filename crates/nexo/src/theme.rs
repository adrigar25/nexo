//! Medidas, colores y letras de Nexo. Ningún color, radio o tamaño suelto fuera de aquí
//! (salvo los dibujos de los aparatos, en `art.rs`).

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak};
use eframe::epaint::text::VariationCoords;
use hub_core::Rgb;

/// Lectura de un DWORD del registro de usuario (falso en las pruebas).
pub trait RegRead {
    fn dword(&self, path: &str, name: &str) -> Option<u32>;
}

/// Acrylic solo si la transparencia de Windows está activada.
pub fn should_use_acrylic(reg: &dyn RegRead) -> bool {
    reg.dword(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency") != Some(0)
}

/// Blanco con opacidad `a` (0..1).
pub fn white(a: f32) -> Color32 {
    Color32::from_white_alpha((255.0 * a.clamp(0.0, 1.0)) as u8)
}

/// Negro con opacidad `a` (0..1).
pub fn black(a: f32) -> Color32 {
    Color32::from_black_alpha((255.0 * a.clamp(0.0, 1.0)) as u8)
}

pub fn rgb32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// HSV en espacio sRGB (como los selectores de color de las webs): h, s y v en 0..1.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> Rgb {
    let f = |n: f32| {
        let k = (n + h.rem_euclid(1.0) * 6.0) % 6.0;
        let x = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
        (x.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Rgb::new(f(5.0), f(3.0), f(1.0))
}

pub fn rgb_to_hsv(c: Rgb) -> (f32, f32, f32) {
    let (r, g, b) = (c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let mut h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h, if max > 0.0 { d / max } else { 0.0 }, max)
}

/// Grosor de letra.
#[derive(Clone, Copy)]
pub enum W {
    Regular,
    Semi,
    /// Números grandes.
    #[allow(dead_code)]
    Light,
    /// Títulos.
    Display,
    Icon,
}

pub fn font(size: f32, w: W) -> FontId {
    let family = match w {
        W::Regular => FontFamily::Proportional,
        W::Semi => FontFamily::Name("semi".into()),
        W::Light => FontFamily::Name("light".into()),
        W::Display => FontFamily::Name("display".into()),
        W::Icon => FontFamily::Name("icons".into()),
    };
    FontId::new(size, family)
}

/// Texto e iconos sobre blanco (el mismo de la app de música).
pub const INK: Color32 = Color32::from_rgb(19, 21, 28);

#[derive(Clone)]
pub struct Theme {
    pub accent: Color32,
    pub gap: f32,
    pub pad: f32,
    /// Radio de las tarjetas y de lo que va dentro.
    pub r: f32,
    pub r2: f32,
    pub sidebar_w: f32,
    pub scrim: Color32,
    /// Fondo sin Acrylic: el mismo azul casi negro de la app de música.
    pub solid_top: Color32,
    pub solid_bottom: Color32,
    /// Panel liso (como la app de música) y su filo de 1 px.
    pub panel: Color32,
    pub edge: Color32,
    pub t1: Color32,
    pub t2: Color32,
    pub t3: Color32,
    pub warn: Color32,
    pub ok: Color32,
    pub line: Color32,
    pub anim: f32,
}

impl Theme {
    pub fn dark(accent: Rgb) -> Theme {
        Theme {
            accent: rgb32(accent),
            gap: 16.0,
            pad: 20.0,
            r: 12.0,
            r2: 8.0,
            sidebar_w: 236.0,
            scrim: Color32::from_rgba_unmultiplied(19, 21, 28, 224),
            solid_top: Color32::from_rgb(19, 21, 28),
            solid_bottom: Color32::from_rgb(19, 21, 28),
            panel: white(0.035),
            edge: white(0.05),
            t1: white(0.92),
            t2: white(0.60),
            t3: white(0.38),
            warn: Color32::from_rgb(0xFF, 0xB3, 0x5C),
            ok: Color32::from_rgb(0x5B, 0xE3, 0x9A),
            line: white(0.06),
            anim: 0.18,
        }
    }

    /// Color de acento a partir de la luz común: mismo tono, saturación ≤ 0,85 y brillo pleno.
    /// Con la luz en negro se queda el que había.
    pub fn set_accent(&mut self, c: Rgb) {
        let (h, s, v) = rgb_to_hsv(c);
        if v < 0.05 {
            return;
        }
        self.accent = rgb32(hsv_to_rgb(h, s.min(0.85), 1.0));
    }

    /// Fuentes de Windows (Segoe UI Variable con varios grosores y Segoe Fluent Icons).
    pub fn apply(&self, ctx: &egui::Context) {
        let mut fonts = FontDefinitions::default();
        let icons = std::fs::read(r"C:\Windows\Fonts\SegoeIcons.ttf").ok();
        if let Some(b) = &icons {
            fonts.font_data.insert("icons".into(), FontData::from_owned(b.clone()).into());
            fonts.families.insert(FontFamily::Name("icons".into()), vec!["icons".into()]);
        }
        let text = std::fs::read(r"C:\Windows\Fonts\SegUIVar.ttf").ok();
        let faces: [(&str, FontFamily, &[([u8; 4], f32)]); 4] = [
            ("segoe", FontFamily::Proportional, &[(*b"wght", 400.0), (*b"opsz", 10.5)]),
            ("semi", FontFamily::Name("semi".into()), &[(*b"wght", 600.0), (*b"opsz", 10.5)]),
            ("light", FontFamily::Name("light".into()), &[(*b"wght", 300.0), (*b"opsz", 36.0)]),
            ("display", FontFamily::Name("display".into()), &[(*b"wght", 600.0), (*b"opsz", 28.0)]),
        ];
        for (name, family, axes) in faces {
            let list = fonts.families.entry(family).or_default();
            if text.is_some() {
                list.insert(0, name.into());
            }
            if icons.is_some() {
                list.push("icons".into());
            }
            if let Some(b) = &text {
                let tweak = FontTweak { coords: VariationCoords::new(axes.iter().copied()), ..Default::default() };
                fonts.font_data.insert(name.into(), FontData::from_owned(b.clone()).tweak(tweak).into());
            }
        }
        // Las familias con nombre necesitan algo aunque falte Segoe.
        let base = fonts.families[&FontFamily::Proportional].clone();
        for f in ["semi", "light", "display", "icons"] {
            let list = fonts.families.entry(FontFamily::Name(f.into())).or_default();
            if list.is_empty() {
                list.extend(base.clone());
            }
        }
        ctx.set_fonts(fonts);
        let mut v = egui::Visuals::dark();
        v.override_text_color = Some(self.t1);
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = Color32::TRANSPARENT;
        v.extreme_bg_color = white(0.06);
        v.selection.bg_fill = white(0.25);
        v.selection.stroke.color = self.t1;
        v.text_cursor.stroke.color = self.t1;
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.corner_radius = CornerRadius::same(9);
        }
        ctx.all_styles_mut(|s| {
            s.visuals = v.clone();
            s.animation_time = self.anim;
            s.spacing.scroll.bar_width = 6.0;
            s.spacing.scroll.floating = true;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeReg(Option<u32>);
    impl RegRead for FakeReg {
        fn dword(&self, _path: &str, _name: &str) -> Option<u32> {
            self.0
        }
    }

    #[test]
    fn accent_follows_light_but_keeps_last_when_black() {
        let mut t = Theme::dark(Rgb::new(0x5A, 0x81, 0xFF));
        t.set_accent(Rgb::new(0xFF, 0, 0));
        assert_eq!(t.accent, Color32::from_rgb(0xFF, 0x26, 0x26), "rojo puro baja a saturación 0,85");
        t.set_accent(Rgb::new(0, 0, 0));
        assert_eq!(t.accent, Color32::from_rgb(0xFF, 0x26, 0x26));
    }

    #[test]
    fn hsv_roundtrip_matches_web_pickers() {
        assert_eq!(hsv_to_rgb(22.0 / 360.0, 0.9, 1.0), Rgb::new(0xFF, 0x6E, 0x1A), "Math.round(25,5) = 26, como el prototipo");
        for c in [Rgb::new(0xFF, 0x6A, 0x1A), Rgb::new(0x00, 0xC2, 0xFF), Rgb::new(0x21, 0xD4, 0xA6), Rgb::new(9, 9, 9)] {
            let (h, s, v) = rgb_to_hsv(c);
            assert_eq!(hsv_to_rgb(h, s, v), c);
        }
    }

    #[test]
    fn transparency_off_disables_acrylic() {
        assert!(!should_use_acrylic(&FakeReg(Some(0))));
        assert!(should_use_acrylic(&FakeReg(Some(1))));
        assert!(should_use_acrylic(&FakeReg(None)), "sin valor = transparencia activada (lo normal)");
    }

    #[test]
    fn flat_like_the_music_app() {
        let t = Theme::dark(Rgb::new(255, 255, 255));
        assert_eq!(t.scrim, Color32::from_rgba_unmultiplied(19, 21, 28, 224), "mismo fondo que la app de música");
        assert_eq!((t.r, t.r2), (12.0, 8.0));
        assert_eq!(t.panel, white(0.035));
        assert_eq!(t.edge, white(0.05));
    }
}
