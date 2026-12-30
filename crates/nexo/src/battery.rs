//! La pila de los aparatos, dibujada píxel a píxel al tamaño exacto de la pantalla: contorno, hueco y
//! relleno siempre iguales por los cuatro lados y con las curvas paralelas, como las de Apple.

use eframe::egui::{Color32, ColorImage, Context, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use hub_core::battery::Charge;

const GREEN: [f32; 3] = [48.0, 209.0, 88.0];
const ORANGE: [f32; 3] = [255.0, 179.0, 92.0];
/// Muestras por lado de cada píxel.
const SUB: usize = 6;

/// Medidas en píxeles enteros, para que ningún borde quede a medias.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shape {
    line: f32,
    gap: f32,
    nub: f32,
    body: f32,
    round: f32,
}

fn shape(w: usize, h: usize) -> Shape {
    let h = h as f32;
    let line = (h * 0.075).round().max(1.0);
    let gap = (h * 0.09).round().max(1.0);
    let nub = (h * 0.1).round().max(1.0);
    Shape { line, gap, nub, body: w as f32 - nub - line, round: h * 0.32 }
}

/// Distancia a un rectángulo redondeado (negativa dentro).
fn rounded(x: f32, y: f32, (l, t, r, b): (f32, f32, f32, f32), round: f32) -> f32 {
    let round = round.min((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    let qx = (x - (l + r) / 2.0).abs() - (r - l) / 2.0 + round;
    let qy = (y - (t + b) / 2.0).abs() - (b - t) / 2.0 + round;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - round
}

/// Distancia al rayo de «cargando», en una rejilla de 12 de alto centrada en 0.
fn bolt(x: f32, y: f32) -> f32 {
    const P: [(f32, f32); 6] = [(1.4, -6.0), (-3.7, 0.9), (-0.5, 0.9), (-1.4, 6.0), (3.7, -0.9), (0.5, -0.9)];
    let (mut inside, mut near) = (false, f32::MAX);
    for i in 0..P.len() {
        let (a, b) = (P[i], P[(i + 1) % P.len()]);
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let k = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        near = near.min((x - a.0 - k * dx).hypot(y - a.1 - k * dy));
    }
    if inside { -near } else { near }
}

/// Píxeles RGBA (sin multiplicar por la opacidad) de una pila de `w`×`h`.
fn pixels(w: usize, h: usize, value: Option<Charge>) -> Vec<u8> {
    let s = shape(w, h);
    let (wf, hf) = (w as f32, h as f32);
    let inset = s.line + s.gap;
    let full = s.body - 2.0 * inset;
    // Hasta un píxel entero: el corte queda limpio.
    let fill = value.map(|c| (full * c.pct as f32 / 100.0).round().max((hf * 0.12).round().max(1.0)));
    let ink = if value.is_some_and(Charge::low) { ORANGE } else { GREEN };
    let edge = if value.is_some() { 0.42 } else { 0.2 };
    let charging = value.is_some_and(|c| c.charging);
    let k = 12.0 / (hf * 0.86);
    let mut out = Vec::with_capacity(w * h * 4);
    for py in 0..h {
        for px in 0..w {
            let (mut c, mut a) = ([0.0f32; 3], 0.0f32);
            for i in 0..SUB * SUB {
                let x = px as f32 + ((i % SUB) as f32 + 0.5) / SUB as f32;
                let y = py as f32 + ((i / SUB) as f32 + 0.5) / SUB as f32;
                let spark = if charging { bolt((x - s.body / 2.0) * k, (y - hf / 2.0) * k) } else { f32::MAX };
                let shell = rounded(x, y, (0.0, 0.0, s.body, hf), s.round);
                let inner = rounded(x, y, (inset, inset, s.body - inset, hf - inset), s.round - inset);
                let level = fill.is_some_and(|f| inner <= 0.0 && rounded(x, y, (inset - hf, 0.0, inset + f, hf), hf * 0.07) <= 0.0);
                // Medio óvalo pegado al borde derecho.
                let nub = x > wf - s.nub && ((x - wf + s.nub) / s.nub).hypot((y - hf / 2.0) / (hf * 0.19)) <= 1.0;
                let (col, op) = if spark <= 0.0 {
                    ([255.0; 3], 1.0)
                } else if spark < hf * 0.09 * k {
                    continue; // hueco alrededor del rayo
                } else if level {
                    (ink, 1.0)
                } else if (shell <= 0.0 && shell > -s.line) || nub {
                    ([255.0; 3], edge)
                } else {
                    continue;
                };
                (0..3).for_each(|i| c[i] += col[i] * op);
                a += op;
            }
            let un = |v: f32| if a > 0.0 { (v / a).round() as u8 } else { 0 };
            out.extend([un(c[0]), un(c[1]), un(c[2]), (a / (SUB * SUB) as f32 * 255.0).round() as u8]);
        }
    }
    out
}

/// Pinta la pila en `r`, ajustada a los píxeles de la pantalla.
pub fn draw(p: &Painter, r: Rect, value: Option<Charge>) {
    let ppp = p.pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let (w, h) = ((r.width() * ppp).round().max(8.0) as usize, (r.height() * ppp).round().max(6.0) as usize);
    let tex = texture(p.ctx(), w, h, value);
    let at = Rect::from_min_size(Pos2::new(snap(r.left()), snap(r.top())), Vec2::new(w as f32, h as f32) / ppp);
    p.image(tex.id(), at, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
}

/// Un dibujo por sitio y tamaño; solo se rehace si cambia la carga.
fn texture(ctx: &Context, w: usize, h: usize, value: Option<Charge>) -> TextureHandle {
    let key = value.map(|c| (c.pct, c.charging));
    let id = Id::unique(("pila", w, h, key));
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    let img = ColorImage::from_rgba_unmultiplied([w, h], &pixels(w, h, value));
    let t = ctx.load_texture("pila", img, TextureOptions::NEAREST);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(usize, usize); 5] = [(28, 14), (30, 14), (35, 18), (54, 26), (81, 39)];

    fn at(img: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
        img[(y * w + x) * 4..][..4].try_into().unwrap()
    }

    fn green(p: [u8; 4]) -> bool {
        p[3] == 255 && p[..3] == [48, 209, 88]
    }

    #[test]
    fn the_gap_around_the_charge_is_the_same_on_every_side() {
        for (w, h) in SIZES {
            let img = pixels(w, h, Some(Charge::new(100, false)));
            let s = shape(w, h);
            let body = s.body as usize;
            let row: Vec<usize> = (0..w).filter(|x| green(at(&img, w, *x, h / 2))).collect();
            let col: Vec<usize> = (0..h).filter(|y| green(at(&img, w, body / 2, *y))).collect();
            let sides = [row[0], body - 1 - row[row.len() - 1], col[0], h - 1 - col[col.len() - 1]];
            assert_eq!(sides, [(s.line + s.gap) as usize; 4], "{w}x{h}");
        }
    }

    #[test]
    fn it_is_the_same_upside_down() {
        for (w, h) in SIZES {
            let img = pixels(w, h, Some(Charge::new(53, false)));
            for y in 0..h {
                for x in 0..w {
                    let (a, b) = (at(&img, w, x, y), at(&img, w, x, h - 1 - y));
                    assert!(a[3].abs_diff(b[3]) <= 1, "{w}x{h} en {x},{y}");
                }
            }
        }
    }

    #[test]
    fn the_charge_fills_in_proportion_and_is_always_seen() {
        let lit = |pct| {
            let img = pixels(54, 26, Some(Charge::new(pct, false)));
            (0..54).filter(|x| green(at(&img, 54, *x, 13))).count() as f32
        };
        let full = lit(100);
        assert!((lit(50) - full / 2.0).abs() <= 1.0);
        assert!(lit(0) >= 1.0 || { let i = pixels(54, 26, Some(Charge::new(0, false))); at(&i, 54, 5, 13)[..3] == [255, 179, 92] });
        let none = pixels(54, 26, None);
        assert_eq!(at(&none, 54, 20, 13)[3], 0, "sin datos, vacía");
    }

    #[test]
    fn low_is_orange_and_the_bolt_is_white_with_a_gap() {
        let img = pixels(54, 26, Some(Charge::new(15, false)));
        assert_eq!(at(&img, 54, 5, 13), [255, 179, 92, 255]);
        let img = pixels(54, 26, Some(Charge::new(100, true)));
        let c = (shape(54, 26).body / 2.0) as usize;
        assert_eq!(at(&img, 54, c, 13), [255, 255, 255, 255]);
        assert!((0..54).any(|x| x > 8 && x < c && at(&img, 54, x, 13)[3] < 60), "hueco entre el rayo y el verde");
    }
}
