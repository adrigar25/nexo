//! Iconos de batería para junto al reloj: la silueta del aparato y debajo su barra de carga.
//! Se ven a 16 píxeles, así que todo está pensado en una rejilla de 16.

use hub_core::battery::Charge;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Headset,
}

const GREEN: [f32; 3] = [91.0, 227.0, 154.0];
const ORANGE: [f32; 3] = [255.0, 179.0, 92.0];

/// Distancia a un rectángulo redondeado (negativa dentro).
fn rounded(x: f32, y: f32, c: (f32, f32), half: (f32, f32), r: f32) -> f32 {
    let (qx, qy) = ((x - c.0).abs() - half.0 + r, (y - c.1).abs() - half.1 + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn shape(kind: Kind, x: f32, y: f32) -> bool {
    match kind {
        Kind::Mouse => {
            let d = rounded(x, y, (8.0, 5.5), (3.75, 5.5), 3.75);
            (-1.4..=0.0).contains(&d) || ((x - 8.0).abs() <= 0.7 && (2.6..=5.2).contains(&y))
        }
        Kind::Headset => {
            let d = (x - 8.0).hypot(y - 6.0);
            let band = y <= 6.0 && (4.4..=5.9).contains(&d);
            band || rounded((x - 8.0).abs(), y, (4.6, 8.0), (1.6, 3.0), 1.2) <= 0.0
        }
    }
}

/// Rayo de «cargando»: al lado del ratón, que se aparta, y en el hueco de los cascos.
/// `grow` lo engorda para separarlo del dibujo.
fn bolt(kind: Kind, x: f32, y: f32, grow: f32) -> bool {
    let (x, y) = match kind {
        Kind::Mouse => (x - 4.6, y + 0.5),
        Kind::Headset => ((x - 8.0) / 0.8 + 8.0, (y - 7.0) / 0.8 + 6.1),
    };
    const P: [(f32, f32); 6] = [(9.0, 1.6), (5.4, 6.7), (7.6, 6.7), (7.0, 10.6), (10.6, 5.3), (8.4, 5.3)];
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
    inside || near < grow
}

/// Icono de `n`×`n` en RGBA. `None`: el aparato está apagado y sale tenue, sin carga.
pub fn rgba(n: usize, kind: Kind, value: Option<Charge>) -> Vec<u8> {
    const SUB: usize = 4;
    let fill = value.map(|v| (15.0 * v.pct as f32 / 100.0).max(1.5));
    let level = if value.is_some_and(Charge::low) { ORANGE } else { GREEN };
    let charging = value.is_some_and(|v| v.charging);
    let ink = if value.is_some() { 1.0 } else { 0.45 };
    let mut out = Vec::with_capacity(n * n * 4);
    for py in 0..n {
        for px in 0..n {
            // Color ya multiplicado por su opacidad, promediando varias muestras por píxel.
            let (mut c, mut a) = ([0.0f32; 3], 0.0f32);
            for s in 0..SUB * SUB {
                let at = |p: usize, k: usize| (p as f32 + (k as f32 + 0.5) / SUB as f32) * 16.0 / n as f32;
                let (x, y) = (at(px, s % SUB), at(py, s / SUB));
                let (col, k) = if rounded(x, y, (8.0, 14.0), (7.5, 2.0), 1.5) <= 0.0 {
                    if fill.is_some_and(|f| x <= 0.5 + f) { (level, 1.0) } else { ([255.0; 3], 0.28) }
                } else if charging && bolt(kind, x, y, 0.15) {
                    (GREEN, 1.0)
                } else if charging && bolt(kind, x, y, 0.9) {
                    continue;
                } else if shape(kind, if charging && kind == Kind::Mouse { x + 3.6 } else { x }, y) {
                    ([255.0; 3], ink)
                } else {
                    continue;
                };
                (0..3).for_each(|i| c[i] += col[i] * k);
                a += k;
            }
            let un = |v: f32| if a > 0.0 { (v / a).round() as u8 } else { 0 };
            out.extend([un(c[0]), un(c[1]), un(c[2]), (a / (SUB * SUB) as f32 * 255.0).round() as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Píxeles de la fila de la barra con color de carga.
    fn lit(v: Option<u8>) -> usize {
        let img = rgba(32, Kind::Mouse, v.map(|v| Charge::new(v, false)));
        (0..32).filter(|x| { let i = (28 * 32 + x) * 4; img[i + 3] > 200 }).count()
    }

    #[test]
    fn the_bar_grows_with_the_charge() {
        assert!(lit(Some(100)) >= 29);
        assert!((14..=17).contains(&lit(Some(50))), "{}", lit(Some(50)));
        assert!(lit(Some(1)) >= 2, "algo se tiene que ver");
        assert_eq!(lit(None), 0, "apagado, sin carga");
    }

    #[test]
    fn low_is_orange_and_each_device_has_its_shape() {
        let px = |v, on| { let i = (28 * 32 + 2) * 4; rgba(32, Kind::Mouse, Some(Charge::new(v, on)))[i..i + 3].to_vec() };
        assert_eq!(px(20, false), [255, 179, 92]);
        assert_eq!(px(21, false), [91, 227, 154]);
        assert_eq!(px(20, true), [91, 227, 154], "si ya está cargando no avisa");
        let bolt = |on| { let i = (12 * 32 + 16) * 4; rgba(32, Kind::Headset, Some(Charge::new(50, on)))[i..i + 4].to_vec() };
        assert_eq!((bolt(true), bolt(false)[3]), (vec![91, 227, 154, 255], 0), "el rayo");
        assert_ne!(rgba(32, Kind::Mouse, None), rgba(32, Kind::Headset, None));
    }
}
