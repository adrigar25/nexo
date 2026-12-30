//! Réplica 3D de la torre, hecha a partir de un vídeo del equipo real.
//! Medidas en milímetros: `x` va de la trasera (0) al frontal (525), `y` del suelo (0) al techo (550)
//! y `z` del lateral de chapa (0) al de cristal (315).

#[cfg(test)]
use crate::art::Part;
use eframe::egui::{self, Pos2, Rect, Vec2};
use eframe::glow::{self, HasContext};
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Mutex};

type V3 = [f32; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> V3 {
    mul(a, 1.0 / dot(a, a).sqrt().max(1e-6))
}
/// Dos ejes perpendiculares a `n`.
fn basis(n: V3) -> (V3, V3) {
    let up = if n[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = unit(cross(up, n));
    (u, cross(n, u))
}

// ------------------------------------------------------------------ luces

/// Cada punto de luz de la torre, con su sitio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Led {
    FrontTop,
    FrontBottom,
    Top1,
    Top2,
    Top3,
    Pump,
    Ram1,
    Ram2,
    GpuLogo,
    GpuFans,
    Holder,
    Board,
}

const LEDS: usize = 12;

impl Led {
    pub const ALL: [Led; LEDS] =
        [Led::FrontTop, Led::FrontBottom, Led::Top1, Led::Top2, Led::Top3, Led::Pump, Led::Ram1, Led::Ram2, Led::GpuLogo, Led::GpuFans, Led::Holder, Led::Board];

    /// Aparato que manda en esta luz. Los ventiladores de la caja y el soporte van a la placa.
    #[cfg(test)]
    fn part(self) -> Part {
        match self {
            Led::FrontTop | Led::FrontBottom | Led::Holder | Led::Board => Part::Board,
            Led::Top1 | Led::Top2 | Led::Top3 | Led::Pump => Part::Aio,
            Led::Ram1 | Led::Ram2 => Part::Ram,
            Led::GpuLogo | Led::GpuFans => Part::Gpu,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Led::FrontTop => "Ventilador delantero de arriba",
            Led::FrontBottom => "Ventilador delantero de abajo",
            Led::Top1 | Led::Top2 | Led::Top3 => "Ventiladores del radiador",
            Led::Pump => "Bomba",
            Led::Ram1 | Led::Ram2 => "Memoria",
            Led::GpuLogo | Led::GpuFans => "Gráfica",
            Led::Holder => "Soporte de la gráfica",
            Led::Board => "Luz de la placa",
        }
    }

    /// Centro de la luz, tamaño de su resplandor y fuerza con la que alumbra.
    fn at(self) -> (V3, f32, f32) {
        match self {
            Led::FrontTop => ([486.0, FRONT[0], FZ], 105.0, 0.7),
            Led::FrontBottom => ([486.0, FRONT[1], FZ], 105.0, 0.7),
            Led::Top1 => ([140.0, 424.0, 200.0], 95.0, 0.8),
            Led::Top2 => ([260.0, 424.0, 200.0], 95.0, 0.8),
            Led::Top3 => ([380.0, 424.0, 200.0], 95.0, 0.8),
            Led::Pump => ([141.5, 324.0, 172.0], 95.0, 1.0),
            Led::Ram1 => ([207.0, 325.0, 152.0], 1.0, 0.3),
            Led::Ram2 => ([226.5, 325.0, 152.0], 1.0, 0.3),
            Led::GpuLogo => ([252.0, 202.0, 243.0], 1.0, 0.2),
            Led::GpuFans => ([158.0, 186.0, 165.0], 1.0, 0.35),
            Led::Holder => ([175.0, 174.0, 244.0], 1.0, 0.30),
            Led::Board => ([222.0, 178.0, 116.0], 1.0, 0.5),
        }
    }

    /// Centro y fuerza ahora mismo: la luz que cruza el soporte se los lleva con ella.
    fn now(self, run: Option<f32>) -> (V3, f32) {
        let (p, _, k) = self.at();
        match run.filter(|_| self == Led::Holder) {
            Some(x) => ([50.0 + 244.0 * (x * 1.3 - 0.12).clamp(0.0, 1.0), p[1], p[2]], k * 0.5 * (1.0 - ((x - 0.85) / 0.15).clamp(0.0, 1.0))),
            None => (p, k),
        }
    }

    /// Caja que se puede señalar con el ratón.
    fn bounds(self) -> (V3, V3) {
        let around = |c: V3, h: V3| (sub(c, h), add(c, h));
        match self {
            Led::FrontTop => around([490.0, FRONT[0], FZ], [14.0, 98.0, 100.0]),
            Led::FrontBottom => around([490.0, FRONT[1], FZ], [14.0, 98.0, 100.0]),
            Led::Top1 => around([140.0, 440.0, 200.0], [60.0, 14.0, 60.0]),
            Led::Top2 => around([260.0, 440.0, 200.0], [60.0, 14.0, 60.0]),
            Led::Top3 => around([380.0, 440.0, 200.0], [60.0, 14.0, 60.0]),
            Led::Pump => around([141.5, 324.0, 132.0], [38.0, 38.0, 32.0]),
            Led::Ram1 => around([207.0, 325.0, 124.0], [6.0, 68.0, 26.0]),
            Led::Ram2 => around([226.5, 325.0, 124.0], [6.0, 68.0, 26.0]),
            Led::GpuLogo | Led::GpuFans => ([8.0, 192.0, 104.0], [308.0, 246.0, 238.0]),
            Led::Holder => ([4.0, 162.0, 226.0], [306.0, 190.0, 240.0]),
            Led::Board => ([137.0, 154.0, 100.0], [236.0, 234.0, 120.0]),
        }
    }
}

// ------------------------------------------------------------------ malla

/// Vértice: posición, normal, color, luz que lleva (−1 ninguna), fuerza de esa luz y brillo.
const FLOATS: usize = 12;

#[derive(Clone, Copy)]
struct Mat {
    c: V3,
    led: f32,
    k: f32,
    gloss: f32,
}

const fn paint(c: V3, gloss: f32) -> Mat {
    Mat { c, led: -1.0, k: 0.0, gloss }
}
fn lit(led: Led, k: f32) -> Mat {
    Mat { c: [0.13, 0.135, 0.15], led: led as u8 as f32, k, gloss: 0.2 }
}

const CASE: Mat = paint([0.023, 0.024, 0.028], 0.40);
const TRAY: Mat = paint([0.020, 0.021, 0.026], 0.20);
const EDGE: Mat = paint([0.030, 0.032, 0.038], 0.45);
const PCB: Mat = paint([0.012, 0.014, 0.018], 0.35);
const METAL: Mat = paint([0.060, 0.063, 0.072], 0.6);
const STEEL: Mat = paint([0.26, 0.27, 0.30], 0.7);
const RUBBER: Mat = paint([0.018, 0.019, 0.022], 0.35);
const CABLE: Mat = paint([0.085, 0.088, 0.098], 0.10);
/// Cristal con el borde impreso en negro.
const GLOSS: Mat = paint([0.008, 0.009, 0.011], 1.0);
const INK: Mat = paint([0.62, 0.65, 0.70], 0.1);

#[derive(Default)]
struct Mesh {
    v: Vec<f32>,
}

impl Mesh {
    fn vert(&mut self, p: V3, n: V3, m: Mat) {
        self.v.extend([p[0], p[1], p[2], n[0], n[1], n[2], m.c[0], m.c[1], m.c[2], m.led, m.k, m.gloss]);
    }
    fn quad(&mut self, q: [V3; 4], m: Mat) {
        let n = unit(cross(sub(q[1], q[0]), sub(q[2], q[0])));
        for i in [0, 1, 2, 0, 2, 3] {
            self.vert(q[i], n, m);
        }
    }
    /// Caja con centro, tres ejes unitarios y medias medidas.
    fn obox(&mut self, c: V3, ax: [V3; 3], h: V3, m: Mat) {
        for i in 0..3 {
            let (n, u, v) = (ax[i], mul(ax[(i + 1) % 3], h[(i + 1) % 3]), mul(ax[(i + 2) % 3], h[(i + 2) % 3]));
            for s in [1.0, -1.0] {
                let o = add(c, mul(n, h[i] * s));
                let u = mul(u, s);
                self.quad([sub(sub(o, u), v), sub(add(o, u), v), add(add(o, u), v), add(sub(o, u), v)], m);
            }
        }
    }
    fn cube(&mut self, a: V3, b: V3, m: Mat) {
        let (c, h) = (mul(add(a, b), 0.5), mul(sub(b, a), 0.5));
        self.obox(c, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], h, m);
    }
    /// Perfil plano en `xy` levantado de `z0` a `z1` (perfil convexo, en sentido antihorario).
    fn prism(&mut self, poly: &[[f32; 2]], z0: f32, z1: f32, m: Mat) {
        let at = |p: [f32; 2], z: f32| [p[0], p[1], z];
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            self.quad([at(a, z1), at(a, z0), at(b, z0), at(b, z1)], m);
        }
        for i in 1..poly.len() - 1 {
            for (z, n) in [(z1, 1.0), (z0, -1.0)] {
                for p in [poly[0], poly[i], poly[i + 1]] {
                    self.vert(at(p, z), [0.0, 0.0, n], m);
                }
            }
        }
    }
    /// Corona entre dos radios sobre el plano de normal `n`; el material cambia de dentro afuera.
    fn disc(&mut self, c: V3, n: V3, r: [f32; 2], inner: Mat, outer: Mat, seg: usize) {
        let (u, v) = basis(n);
        let at = |a: f32, r: f32| add(c, add(mul(u, r * a.cos()), mul(v, r * a.sin())));
        for i in 0..seg {
            let (a, b) = (i as f32 / seg as f32 * TAU, (i + 1) as f32 / seg as f32 * TAU);
            for (x, rr, m) in [(a, r[0], inner), (a, r[1], outer), (b, r[1], outer), (a, r[0], inner), (b, r[1], outer), (b, r[0], inner)] {
                self.vert(at(x, rr), n, m);
            }
        }
    }
    /// Pared de cilindro o cono a lo largo de `n`. `side` = 1 mira afuera y −1 adentro.
    fn wall(&mut self, c: V3, n: V3, r: [f32; 2], h: f32, side: f32, m: Mat, seg: usize) {
        let (u, v) = basis(n);
        let dir = |a: f32| add(mul(u, a.cos()), mul(v, a.sin()));
        let top = add(c, mul(n, h));
        for i in 0..seg {
            let (a, b) = (dir(i as f32 / seg as f32 * TAU), dir((i + 1) as f32 / seg as f32 * TAU));
            for (d, k) in [(a, 0), (b, 0), (b, 1), (a, 0), (b, 1), (a, 1)] {
                self.vert(add(if k == 0 { c } else { top }, mul(d, r[k])), mul(d, side), m);
            }
        }
    }
    fn cyl(&mut self, c: V3, n: V3, r: f32, h: f32, m: Mat, seg: usize) {
        self.wall(c, n, [r, r], h, 1.0, m, seg);
        self.disc(add(c, mul(n, h)), n, [0.0, r], m, m, seg);
        self.disc(c, mul(n, -1.0), [0.0, r], m, m, seg);
    }
    /// Tubo redondo por una curva suave que pasa por los puntos.
    fn tube(&mut self, pts: &[V3], r: f32, m: Mat) {
        let g = |i: isize| pts[i.clamp(0, pts.len() as isize - 1) as usize];
        let mut path = vec![];
        for i in 0..pts.len() as isize - 1 {
            let (a, b, c, d) = (g(i - 1), g(i), g(i + 1), g(i + 2));
            for s in 0..10 {
                let t = s as f32 / 10.0;
                path.push(std::array::from_fn(|k| 0.5 * (2.0 * b[k] + (c[k] - a[k]) * t + (2.0 * a[k] - 5.0 * b[k] + 4.0 * c[k] - d[k]) * t * t + (3.0 * b[k] - a[k] - 3.0 * c[k] + d[k]) * t * t * t)));
            }
        }
        path.push(pts[pts.len() - 1]);
        // El marco se arrastra por la curva para que el tubo no se retuerza.
        let mut u = basis(unit(sub(path[1], path[0]))).0;
        let mut last: Option<Vec<(V3, V3)>> = None;
        for i in 0..path.len() {
            let t = unit(sub(path[(i + 1).min(path.len() - 1)], path[i.saturating_sub(1)]));
            u = unit(sub(u, mul(t, dot(u, t))));
            let v = cross(t, u);
            let ring: Vec<(V3, V3)> = (0..=12).map(|k| k as f32 / 12.0 * TAU).map(|a| add(mul(u, a.cos()), mul(v, a.sin()))).map(|n| (add(path[i], mul(n, r)), n)).collect();
            if let Some(l) = &last {
                for k in 0..12 {
                    for (p, n) in [l[k], ring[k], ring[k + 1], l[k], ring[k + 1], l[k + 1]] {
                        self.vert(p, n, m);
                    }
                }
            }
            last = Some(ring);
        }
    }
    /// Esfera, con un color según la dirección. `cap` la corta por arriba (1 = entera).
    fn ball(&mut self, c: V3, r: f32, cap: f32, m: impl Fn(V3) -> Mat) {
        let (w, h) = (72, 40);
        let at = |i: usize, j: usize| {
            let (a, b) = (i as f32 / w as f32 * TAU, (j as f32 / h as f32 * 2.0 - 1.0) * cap * PI / 2.0);
            [b.cos() * a.cos(), b.sin(), b.cos() * a.sin()]
        };
        for (i, j) in (0..w).flat_map(|i| (0..h).map(move |j| (i, j))) {
            for (a, b) in [(i, j), (i + 1, j), (i + 1, j + 1), (i, j), (i + 1, j + 1), (i, j + 1)] {
                let n = at(a, b);
                self.vert(add(c, mul(n, r)), n, m(n));
            }
        }
    }
    /// Polígono plano y convexo.
    fn poly(&mut self, p: &[V3], m: Mat) {
        let n = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        for i in 1..p.len() - 1 {
            for q in [p[0], p[i], p[i + 1]] {
                self.vert(q, n, m);
            }
        }
    }
    /// Cuerpo convexo que envuelve unos pocos puntos: para piezas con esquinas cortadas.
    fn hull(&mut self, p: &[V3], m: Mat) {
        let mid = mul(p.iter().fold([0.0; 3], |a, b| add(a, *b)), 1.0 / p.len() as f32);
        let mut seen: Vec<V3> = vec![];
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                for k in j + 1..p.len() {
                    let n = cross(sub(p[j], p[i]), sub(p[k], p[i]));
                    if dot(n, n) < 1e-3 {
                        continue;
                    }
                    let n = mul(unit(n), if dot(n, sub(p[i], mid)) < 0.0 { -1.0 } else { 1.0 });
                    if seen.iter().any(|s| dot(*s, n) > 0.99999) || p.iter().any(|q| dot(n, sub(*q, p[i])) > 0.01) {
                        continue;
                    }
                    seen.push(n);
                    let mut face: Vec<V3> = p.iter().copied().filter(|q| dot(n, sub(*q, p[i])).abs() <= 0.01).collect();
                    let c = mul(face.iter().fold([0.0; 3], |a, b| add(a, *b)), 1.0 / face.len() as f32);
                    let (u, v) = basis(n);
                    let angle = |q: &V3| dot(sub(*q, c), v).atan2(dot(sub(*q, c), u));
                    face.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
                    for a in 0..face.len() {
                        for q in [c, face[a], face[(a + 1) % face.len()]] {
                            self.vert(q, n, m);
                        }
                    }
                }
            }
        }
    }
    /// Chapa con huecos rectangulares. Las medidas van sobre `u` y `v`: [desde u, desde v, hasta u, hasta v].
    fn plate(&mut self, o: V3, u: V3, v: V3, r: [f32; 4], th: f32, holes: &[[f32; 4]], m: Mat) {
        let cuts = |a: usize| {
            let mut c: Vec<f32> = holes.iter().flat_map(|h| [h[a], h[a + 2]]).chain([r[a], r[a + 2]]).filter(|x| (r[a]..=r[a + 2]).contains(x)).collect();
            c.sort_by(f32::total_cmp);
            c.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            c
        };
        let (us, vs) = (cuts(0), cuts(1));
        for y in vs.windows(2) {
            let mut from = None;
            for x in us.windows(2) {
                let (cx, cy) = ((x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0);
                let hole = holes.iter().any(|h| cx > h[0] && cx < h[2] && cy > h[1] && cy < h[3]);
                if !hole {
                    from.get_or_insert(x[0]);
                }
                let last = x[1] == us[us.len() - 1];
                if let (true, Some(a)) = (hole || last, from) {
                    let b = if hole { x[0] } else { x[1] };
                    let c = add(o, add(mul(u, (a + b) / 2.0), mul(v, cy)));
                    self.obox(c, [u, v, cross(u, v)], [(b - a) / 2.0, (y[1] - y[0]) / 2.0, th / 2.0], m);
                    from = None;
                }
            }
        }
    }
    /// La rejilla de la casa: columnas de trapecios encontrados, como hexágonos partidos por la mitad.
    fn traps(&mut self, o: V3, u: V3, v: V3, n: [usize; 2], cell: [f32; 2], bar: f32, th: f32, m: Mat) {
        let w = cross(u, v);
        let at = |x: f32, y: f32| add(o, add(mul(u, x), mul(v, y)));
        let (lu, lv) = (n[0] as f32 * cell[0], n[1] as f32 * cell[1]);
        for i in 0..=n[0] {
            self.obox(at(i as f32 * cell[0], lv / 2.0), [u, v, w], [bar / 2.0, lv / 2.0, th / 2.0], m);
        }
        for y in [0.0, lv] {
            self.obox(at(lu / 2.0, y), [u, v, w], [lu / 2.0, bar / 2.0, th / 2.0], m);
        }
        let slope = cell[0] * 0.20;
        for (i, j) in (0..n[0]).flat_map(|i| (1..n[1]).map(move |j| (i, j))) {
            let s = if (i + j) % 2 == 0 { slope } else { -slope };
            let (x, y) = (i as f32 * cell[0], j as f32 * cell[1]);
            let (a, b) = (at(x, y - s), at(x + cell[0], y + s));
            let t = unit(sub(b, a));
            self.obox(mul(add(a, b), 0.5), [t, cross(w, t), w], [cell[0] / 2.0, bar / 2.0, th / 2.0], m);
        }
    }
    /// Emblema de Thermaltake: dos tes unidas.
    fn tt(&mut self, o: V3, u: V3, v: V3, h: f32, m: Mat) {
        let w = cross(u, v);
        for (x, y, hx, hy) in [(0.62, 0.86, 0.62, 0.14), (0.46, 0.40, 0.15, 0.40), (0.92, 0.40, 0.15, 0.40), (0.10, 0.70, 0.10, 0.12), (1.36, 0.93, 0.08, 0.07)] {
            self.obox(add(o, add(mul(u, x * h), mul(v, y * h))), [u, v, w], [hx * h, hy * h, 0.3], m);
        }
    }
    /// Chapa perforada: rejilla de barras en el plano de `u` y `v`.
    fn mesh(&mut self, o: V3, u: V3, v: V3, size: [f32; 2], step: f32, bar: f32, m: Mat) {
        let n = cross(u, v);
        for (a, b, la, lb) in [(u, v, size[0], size[1]), (v, u, size[1], size[0])] {
            let k = (la / step).round().max(1.0) as usize;
            for i in 0..=k {
                let c = add(o, add(mul(a, la * i as f32 / k as f32), mul(b, lb / 2.0)));
                self.obox(c, [a, b, n], [bar / 2.0, lb / 2.0, 1.0], m);
            }
        }
    }
    /// Placa con el agujero redondo `r`. `edge` da la distancia al borde de fuera en cada dirección.
    fn frame(&mut self, c: V3, n: V3, edge: &dyn Fn(V3) -> f32, r: f32, t: f32, m: Mat) {
        let (u, v) = basis(n);
        const SEG: usize = 128;
        let p = |i: usize, out: bool, s: f32| {
            let a = i as f32 / SEG as f32 * TAU;
            let d = add(mul(u, a.cos()), mul(v, a.sin()));
            add(add(c, mul(n, t * s)), mul(d, if out { edge(d) } else { r }))
        };
        for i in 0..SEG {
            for s in [1.0, -1.0] {
                for q in [p(i, false, s), p(i, true, s), p(i + 1, true, s), p(i, false, s), p(i + 1, true, s), p(i + 1, false, s)] {
                    self.vert(q, mul(n, s), m);
                }
            }
            self.quad([p(i, true, -1.0), p(i + 1, true, -1.0), p(i + 1, true, 1.0), p(i, true, 1.0)], m);
        }
    }
    /// Ventilador en marcha: marco, aspas translúcidas y buje. `n` mira hacia donde se ve el buje.
    fn fan(&mut self, c: V3, n: V3, size: f32, kind: Kind, led: Option<Led>, k: f32, haze: &mut Mesh) {
        let (u, v) = basis(n);
        let up = |h: f32| add(c, mul(n, h));
        let glow = |k: f32| led.map_or(STEEL, |l| lit(l, k));
        // Lo translúcido: color propio, luz que recoge y lo opaco que es.
        let clear = |c: f32, k: f32, a: f32| Mat { c: [c, c, c * 1.03], led: led.map_or(-2.0, |l| l as u8 as f32), k, gloss: a };
        let (half, t) = (size / 2.0, 12.0);
        let (r, hub, blades) = match kind {
            Kind::Front => (half - 5.0, size * 0.165, 11.0),
            Kind::Radiator => (half - 3.5, size * 0.19, 9.0),
            Kind::Star => (half - 3.0, size * 0.18, 8.0),
        };
        let square = |d: V3| half / dot(d, u).abs().max(dot(d, v).abs());
        match kind {
            Kind::Front => {
                self.frame(c, n, &|_| r + 3.0, r, t, EDGE);
            }
            Kind::Radiator => self.frame(c, n, &square, r, t, EDGE),
            Kind::Star => {
                // El aro sobresale entre las cuatro orejas de las esquinas, que se estrechan hacia fuera.
                let star = |d: V3| {
                    let (a, b) = (dot(d, u).abs(), dot(d, v).abs());
                    let (along, across) = ((a + b) * 0.7071, (a - b).abs() * 0.7071);
                    let (tip, wing) = (half * 1.27, half * 0.17);
                    // Borde de la punta y lado inclinado de la oreja, hasta tocar el aro.
                    let foot = [half * 0.88, half * 0.47];
                    let flat = tip / along;
                    let slope = (foot[1] - wing) / (tip - foot[0]);
                    let flank = (wing + slope * tip) / (across + slope * along);
                    flat.min(flank).max(half)
                };
                let dark = paint([0.024, 0.027, 0.033], 0.45);
                self.frame(c, n, &star, r, t * 0.35, dark);
                self.frame(c, n, &|_| half, r, t, dark);
            }
        }
        self.wall(up(-t), n, [r, r], 2.0 * t, -1.0, EDGE, 64);
        // Aspas en marcha: transparentes, más claras junto al buje y con la estela de cada una.
        let (seg, rings) = (180, 8);
        let (tint, alpha) = if led.is_some() { (0.11, 0.42) } else { (0.52, 0.58) };
        let at = |i: usize, s: usize| {
            let (f, a) = (i as f32 / rings as f32, s as f32 / seg as f32 * TAU);
            let rr = hub + (r - 1.5 - hub) * f;
            let wave = ((a / TAU * blades - f * 1.1 + 0.25 * f * f).fract() + 1.0).fract();
            let blade = 0.72 + 0.56 * wave * wave;
            (add(c, add(mul(u, rr * a.cos()), mul(v, rr * a.sin()))), clear(tint * blade, k * blade * (0.16 + 1.25 * (1.0 - f).powf(1.6)), alpha * blade))
        };
        for (i, s) in (0..rings).flat_map(|i| (0..seg).map(move |s| (i, s))) {
            for (p, m) in [at(i, s), at(i + 1, s), at(i + 1, s + 1), at(i, s), at(i + 1, s + 1), at(i, s + 1)] {
                haze.vert(p, n, m);
            }
        }
        // Tornillos del marco.
        if kind != Kind::Front {
            let (d, h) = if kind == Kind::Star { (size * 0.437, t * 0.35) } else { (size * 0.438, t) };
            for (a, b) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                let q = add(up(h), add(mul(u, a * d), mul(v, b * d)));
                self.disc(add(q, mul(n, 0.1)), n, [0.0, 4.2], RUBBER, RUBBER, 16);
                self.cyl(q, n, 2.6, 0.8, METAL, 12);
            }
        }
        if kind == Kind::Star {
            // Buje transparente: debajo se ven las bobinas de cobre del motor.
            self.cyl(up(-9.0), n, hub * 0.90, 10.0, paint([0.035, 0.022, 0.016], 0.4), 40);
            for i in 0..5 {
                let a = i as f32 / 5.0 * TAU + 0.3;
                let d = add(mul(u, a.cos()), mul(v, a.sin()));
                self.obox(add(up(3.5), mul(d, hub * 0.52)), [d, cross(n, d), n], [hub * 0.17, hub * 0.20, 2.6], paint([0.52, 0.17, 0.07], 0.8));
            }
            self.cyl(up(1.0), n, hub * 0.24, 6.0, METAL, 24);
            self.disc(up(7.2), n, [hub * 0.10, hub * 0.17], STEEL, STEEL, 20);
            self.disc(up(10.4), n, [hub * 0.88, hub], paint([0.42, 0.44, 0.47], 0.9), paint([0.20, 0.21, 0.23], 0.9), 56);
            haze.wall(up(-8.0), n, [hub, hub], 18.0, 1.0, clear(0.40, 0.0, 0.30), 48);
            haze.disc(up(10.2), n, [0.0, hub * 0.9], clear(0.30, 0.0, 0.10), clear(0.45, 0.0, 0.34), 48);
            return;
        }
        // Buje transparente, que es lo que brilla, y en el centro la pegatina negra.
        let sticker = hub * if kind == Kind::Front { 0.88 } else { 0.80 };
        self.cyl(up(-8.0), n, sticker, 17.0, CASE, 48);
        self.disc(up(9.6), n, [0.0, sticker], GLOSS, GLOSS, 48);
        haze.wall(up(-8.0), n, [hub, hub], 18.0, 1.0, clear(0.12, k.max(0.5) * 1.3, 0.45), 48);
        self.disc(up(9.5), n, [sticker, hub * 1.02], glow(1.6 * k.max(0.8)), glow(1.2 * k.max(0.8)), 56);
        self.disc(up(-8.4), mul(n, -1.0), [sticker, hub * 1.02], glow(k), glow(k), 48);
        if kind == Kind::Radiator {
            self.disc(up(9.9), n, [sticker * 0.42, sticker * 0.48], METAL, METAL, 32);
        }
    }
    /// Rótulo con letra de verdad (las de Windows), relleno a tiras. `h` es el alto de las mayúsculas y `w` el ancho total.
    fn label(&mut self, s: &str, o: V3, u: V3, v: V3, h: f32, face: Face, w: f32, slant: f32, m: Mat) {
        let Some((lines, cap, wide)) = face.outline(s) else {
            return self.text(s, o, u, v, h, m);
        };
        let (ky, kx, n) = (h / cap, w / wide, cross(u, v));
        const CUTS: usize = 30;
        for g in lines {
            let (lo, hi) = g.iter().flatten().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
            for i in 0..CUTS {
                let (y0, y1) = (lo + (hi - lo) * i as f32 / CUTS as f32, lo + (hi - lo) * (i + 1) as f32 / CUTS as f32);
                let mid = (y0 + y1) / 2.0;
                let mut hits: Vec<(f32, [[f32; 2]; 2], i32)> = g
                    .iter()
                    .filter(|e| (e[0][1] <= mid) != (e[1][1] <= mid))
                    .map(|&[a, b]| {
                        let x = |y: f32| {
                            let y = y.clamp(a[1].min(b[1]), a[1].max(b[1]));
                            [a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]), y]
                        };
                        (x(mid)[0], [x(y0), x(y1)], if b[1] > a[1] { 1 } else { -1 })
                    })
                    .collect();
                hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut turn = 0;
                for q in hits.windows(2) {
                    turn += q[0].2;
                    if turn != 0 {
                        let p = |x: f32, y: f32| add(o, add(mul(u, x * kx + y * ky * slant), mul(v, y * ky)));
                        let (l, r) = (q[0].1, q[1].1);
                        for c in [p(l[0][0], y0), p(r[0][0], y0), p(r[1][0], y1), p(l[0][0], y0), p(r[1][0], y1), p(l[1][0], y1)] {
                            self.vert(c, n, m);
                        }
                    }
                }
            }
        }
    }
    /// Texto a trazos: `o` es la esquina de abajo a la izquierda, `u` hacia dónde se lee y `v` hacia arriba.
    fn text(&mut self, s: &str, o: V3, u: V3, v: V3, h: f32, m: Mat) {
        let n = cross(u, v);
        let mut x = 0.0;
        for ch in s.chars() {
            for line in letter(ch) {
                for w in line.windows(2) {
                    let p = |q: (f32, f32)| add(o, add(mul(u, (x + q.0) * h), mul(v, q.1 * h)));
                    let (a, b) = (p(w[0]), p(w[1]));
                    let d = unit(sub(b, a));
                    let l = dot(sub(b, a), d) / 2.0 + h * 0.07;
                    self.obox(mul(add(a, b), 0.5), [d, cross(n, d), n], [l, h * 0.085, 0.35], m);
                }
            }
            x += if ch == 'I' { 0.36 } else if ch == ' ' { 0.45 } else { 0.86 };
        }
    }
}

/// Un rótulo: por letra, sus bordes; y el alto de las mayúsculas y el ancho total.
type Outline = (Vec<Vec<[[f32; 2]; 2]>>, f32, f32);

/// Pesos de la letra de los rótulos.
#[derive(Clone, Copy)]
enum Face {
    Black,
    Bold,
    Light,
}

impl Face {
    /// Bordes de cada letra en unidades de la fuente. `None` si la fuente no está o le falta alguna letra.
    fn outline(self, s: &str) -> Option<Outline> {
        use skrifa::{instance::{LocationRef, Size}, outline::{DrawSettings, OutlinePen}, FontRef, MetadataProvider};
        static FILES: std::sync::OnceLock<[Option<Vec<u8>>; 3]> = std::sync::OnceLock::new();
        let files = FILES.get_or_init(|| ["seguibl", "segoeuib", "segoeuil"].map(|f| std::fs::read(format!(r"C:\Windows\Fonts\{f}.ttf")).ok()));
        #[derive(Default)]
        struct Pen {
            x: f32,
            from: [f32; 2],
            at: [f32; 2],
            edges: Vec<[[f32; 2]; 2]>,
        }
        impl Pen {
            fn go(&mut self, p: [f32; 2]) {
                self.edges.push([self.at, p]);
                self.at = p;
            }
        }
        impl OutlinePen for Pen {
            fn move_to(&mut self, x: f32, y: f32) {
                self.from = [x + self.x, y];
                self.at = self.from;
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.go([x + self.x, y]);
            }
            fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
                let (a, c, b) = (self.at, [cx + self.x, cy], [x + self.x, y]);
                for i in 1..=6 {
                    let t = i as f32 / 6.0;
                    self.go([0, 1].map(|k| a[k] * (1.0 - t) * (1.0 - t) + 2.0 * c[k] * t * (1.0 - t) + b[k] * t * t));
                }
            }
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, y: f32) {
                self.line_to(x, y);
            }
            fn close(&mut self) {
                self.go(self.from);
            }
        }
        let font = FontRef::new(files[self as usize].as_ref()?).ok()?;
        let (size, here) = (Size::new(1000.0), LocationRef::default());
        let (glyphs, map, wide) = (font.outline_glyphs(), font.charmap(), font.glyph_metrics(size, here));
        let cap = font.metrics(size, here).cap_height?;
        let (mut x, mut out) = (0.0, vec![]);
        for ch in s.chars() {
            let id = map.map(ch)?;
            let mut pen = Pen { x, ..Pen::default() };
            glyphs.get(id)?.draw(DrawSettings::unhinted(size, here), &mut pen).ok()?;
            out.push(pen.edges);
            x += wide.advance_width(id)?;
        }
        Some((out, cap, x))
    }
}

/// Las tres clases de ventilador que lleva la torre.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Los de 200 mm de la caja: buje transparente con la pegatina negra de Thermaltake.
    Front,
    /// Los del radiador.
    Radiator,
    /// El MasterFan que venía con el MasterAir MA410M: marco en estrella y bobinas de cobre a la vista.
    Star,
}

/// Trazos de las letras que hacen falta, en un cuadro de 0,62 × 1.
fn letter(c: char) -> &'static [&'static [(f32, f32)]] {
    const W: f32 = 0.62;
    match c {
        'A' => &[&[(0.0, 0.0), (0.31, 1.0), (W, 0.0)], &[(0.12, 0.35), (0.5, 0.35)]],
        'B' => &[&[(0.0, 0.0), (0.0, 1.0), (0.5, 1.0), (W, 0.78), (0.5, 0.52), (0.0, 0.52)], &[(0.5, 0.52), (W, 0.26), (0.5, 0.0), (0.0, 0.0)]],
        'C' => &[&[(W, 1.0), (0.12, 1.0), (0.0, 0.85), (0.0, 0.15), (0.12, 0.0), (W, 0.0)]],
        'E' => &[&[(W, 1.0), (0.0, 1.0), (0.0, 0.0), (W, 0.0)], &[(0.0, 0.5), (0.5, 0.5)]],
        'F' => &[&[(W, 1.0), (0.0, 1.0), (0.0, 0.0)], &[(0.0, 0.5), (0.5, 0.5)]],
        'G' => &[&[(W, 1.0), (0.12, 1.0), (0.0, 0.85), (0.0, 0.15), (0.12, 0.0), (W, 0.0), (W, 0.48), (0.32, 0.48)]],
        'H' => &[&[(0.0, 0.0), (0.0, 1.0)], &[(W, 0.0), (W, 1.0)], &[(0.0, 0.5), (W, 0.5)]],
        'I' => &[&[(0.06, 0.0), (0.06, 1.0)]],
        'K' => &[&[(0.0, 0.0), (0.0, 1.0)], &[(W, 1.0), (0.0, 0.42)], &[(0.18, 0.56), (W, 0.0)]],
        'L' => &[&[(0.0, 1.0), (0.0, 0.0), (W, 0.0)]],
        'M' => &[&[(0.0, 0.0), (0.0, 1.0), (0.31, 0.45), (W, 1.0), (W, 0.0)]],
        'N' => &[&[(0.0, 0.0), (0.0, 1.0), (W, 0.0), (W, 1.0)]],
        'P' => &[&[(0.0, 0.0), (0.0, 1.0), (0.5, 1.0), (W, 0.76), (0.5, 0.5), (0.0, 0.5)]],
        'S' => &[&[(W, 1.0), (0.12, 1.0), (0.0, 0.88), (0.0, 0.62), (0.12, 0.5), (0.5, 0.5), (W, 0.38), (W, 0.12), (0.5, 0.0), (0.0, 0.0)]],
        'U' => &[&[(0.0, 1.0), (0.0, 0.12), (0.12, 0.0), (0.5, 0.0), (W, 0.12), (W, 1.0)]],
        'D' => &[&[(0.0, 0.0), (0.0, 1.0), (0.45, 1.0), (W, 0.8), (W, 0.2), (0.45, 0.0), (0.0, 0.0)]],
        'V' => &[&[(0.0, 1.0), (0.31, 0.0), (W, 1.0)]],
        '0' => &[&[(0.0, 0.0), (0.0, 1.0), (W, 1.0), (W, 0.0), (0.0, 0.0)]],
        '2' => &[&[(0.0, 1.0), (W, 1.0), (W, 0.5), (0.0, 0.5), (0.0, 0.0), (W, 0.0)]],
        '4' => &[&[(0.0, 1.0), (0.0, 0.4), (W, 0.4)], &[(0.5, 1.0), (0.5, 0.0)]],
        '5' => &[&[(W, 1.0), (0.0, 1.0), (0.0, 0.55), (W, 0.55), (W, 0.0), (0.0, 0.0)]],
        '7' => &[&[(0.0, 1.0), (W, 1.0), (0.2, 0.0)]],
        '8' => &[&[(0.0, 0.0), (0.0, 1.0), (W, 1.0), (W, 0.0), (0.0, 0.0)], &[(0.0, 0.5), (W, 0.5)]],
        '.' => &[&[(0.25, 0.0), (0.32, 0.0)]],
        't' => &[&[(0.2, 0.95), (0.2, 0.1), (0.3, 0.0), (0.45, 0.0)], &[(0.05, 0.65), (0.42, 0.65)]],
        'h' => &[&[(0.0, 0.0), (0.0, 1.0)], &[(0.0, 0.55), (0.15, 0.65), (0.42, 0.65), (0.52, 0.5), (0.52, 0.0)]],
        'e' => &[&[(0.0, 0.34), (0.52, 0.34), (0.52, 0.55), (0.42, 0.65), (0.1, 0.65), (0.0, 0.52), (0.0, 0.12), (0.1, 0.0), (0.5, 0.0)]],
        'r' => &[&[(0.08, 0.0), (0.08, 0.65)], &[(0.08, 0.5), (0.22, 0.65), (0.42, 0.65)]],
        'm' => &[&[(0.0, 0.0), (0.0, 0.65), (0.6, 0.65), (0.68, 0.55), (0.68, 0.0)], &[(0.34, 0.65), (0.34, 0.0)]],
        'a' => &[&[(0.05, 0.65), (0.42, 0.65), (0.52, 0.55), (0.52, 0.0), (0.1, 0.0), (0.0, 0.1), (0.0, 0.28), (0.1, 0.36), (0.52, 0.36)]],
        'l' => &[&[(0.22, 1.0), (0.22, 0.0)]],
        'k' => &[&[(0.0, 0.0), (0.0, 1.0)], &[(0.48, 0.65), (0.0, 0.25)], &[(0.16, 0.36), (0.5, 0.0)]],
        'O' => &[&[(0.12, 0.0), (0.0, 0.15), (0.0, 0.85), (0.12, 1.0), (0.5, 1.0), (W, 0.85), (W, 0.15), (0.5, 0.0), (0.12, 0.0)]],
        'R' => &[&[(0.0, 0.0), (0.0, 1.0), (0.5, 1.0), (W, 0.76), (0.5, 0.5), (0.0, 0.5)], &[(0.3, 0.5), (W, 0.0)]],
        'T' => &[&[(0.0, 1.0), (W, 1.0)], &[(0.31, 1.0), (0.31, 0.0)]],
        'X' => &[&[(0.0, 0.0), (W, 1.0)], &[(0.0, 1.0), (W, 0.0)]],
        'Y' => &[&[(0.0, 1.0), (0.31, 0.5), (W, 1.0)], &[(0.31, 0.5), (0.31, 0.0)]],
        _ => &[],
    }
}

const X: V3 = [1.0, 0.0, 0.0];
const Y: V3 = [0.0, 1.0, 0.0];
const Z: V3 = [0.0, 0.0, 1.0];
const LEFT: V3 = [-1.0, 0.0, 0.0];
const DOWN: V3 = [0.0, -1.0, 0.0];
const BACK: V3 = [0.0, 0.0, -1.0];

/// Radio del hueco de la bomba. El sombreador usa el mismo número.
const PUMP_HOLE: f32 = 19.0;
/// Alturas de los dos ventiladores de delante y a qué fondo está su centro.
const FRONT: [f32; 2] = [358.0, 157.0];
const FZ: f32 = 190.0;
/// Vértices del filtro de detrás de la chapa: se quita con ella.
const VEIL: usize = 12;

/// La torre entera: lo opaco, la tapa de chapa y lo transparente.
fn build() -> [Mesh; 3] {
    let (mut m, mut panel, mut g) = (Mesh::default(), Mesh::default(), Mesh::default());
    shell(&mut m, &mut panel, &mut g);
    debug_assert_eq!(g.v.len(), VEIL * FLOATS);
    board(&mut m);
    cooler(&mut m, &mut g);
    card(&mut m);
    back(&mut m);
    // Ventiladores de la caja: dos de 200 mm delante y uno de 120 mm detrás, sin luz.
    for (y, led) in FRONT.into_iter().zip([Led::FrontTop, Led::FrontBottom]) {
        m.fan([490.0, y, FZ], X, 200.0, Kind::Front, Some(led), 0.34, &mut g);
        let ink = paint([0.40, 0.41, 0.43], 0.2);
        m.tt([500.0, y - 3.0, FZ + 12.5], BACK, Y, 17.0, ink);
        m.label("thermaltake", [499.9, y - 14.0, FZ + 16.0], BACK, Y, 5.4, Face::Bold, 32.0, 0.0, ink);
    }
    m.fan([17.0, 366.0, 205.0], X, 120.0, Kind::Star, None, 0.0, &mut g);
    droid(&mut m, [385.0, 46.0, 235.0]);

    let glass = paint([0.0; 3], 0.0);
    g.poly(&[[3.0, 49.0, 314.6], [440.0, 49.0, 314.6], [462.0, 71.0, 314.6], [462.0, 518.0, 314.6], [3.0, 518.0, 314.6]], glass);
    g.poly(&[[524.0, 6.0, 69.0], [524.0, 6.0, 284.0], [524.0, 34.0, 307.0], [524.0, 520.0, 307.0], [524.0, 520.0, 69.0]], glass);
    g.quad([[20.0, 549.2, 302.0], [506.0, 549.2, 302.0], [506.0, 549.2, 69.0], [20.0, 549.2, 69.0]], glass);
    [m, panel, g]
}

/// La caja: Thermaltake View 51 TG ARGB negra, medida sobre sus fotos por los cuatro lados.
/// `g` recibe, lo primero, el filtro de detrás de la chapa (`VEIL` vértices).
fn shell(m: &mut Mesh, panel: &mut Mesh, g: &mut Mesh) {
    let both = |xy: &[[f32; 2]], z0: f32, z1: f32| -> Vec<V3> { xy.iter().flat_map(|p| [[p[0], p[1], z0], [p[0], p[1], z1]]).collect() };
    // Suelo y patas, con las esquinas cortadas.
    m.cube([3.0, 26.0, 2.0], [505.0, 40.0, 313.0], CASE);
    m.hull(&both(&[[0.0, 47.0], [0.0, 4.0], [4.0, 0.0], [84.0, 0.0], [110.0, 23.0], [110.0, 47.0]], 0.0, 315.0), CASE);
    m.hull(&both(&[[400.0, 47.0], [400.0, 23.0], [428.0, 0.0], [475.0, 0.0], [475.0, 47.0]], 0.0, 47.0), CASE);
    m.hull(&[
        [400.0, 47.0, 47.0], [400.0, 23.0, 47.0], [428.0, 0.0, 47.0], [521.0, 0.0, 47.0], [521.0, 47.0, 47.0], [521.0, 47.0, 307.0], [514.0, 47.0, 315.0],
        [521.0, 0.0, 286.0], [490.0, 0.0, 315.0], [428.0, 0.0, 315.0], [400.0, 23.0, 315.0], [400.0, 47.0, 315.0],
    ], CASE);
    for z in [1.0, 313.0] {
        m.cube([110.0, 24.0, z], [400.0, 47.0, z + 1.5], CASE);
    }
    // Rejilla del suelo y las tres placas para discos pequeños.
    for i in 0..44 {
        let x = 30.0 + i as f32 * 9.8;
        m.cube([x, 40.0, 110.0], [x + 4.2, 43.0, 290.0], EDGE);
    }
    for x in [58.0, 172.0, 286.0] {
        m.hull(&[[x, 43.0, 150.0], [x + 82.0, 43.0, 150.0], [x + 82.0, 43.0, 240.0], [x, 43.0, 240.0], [x + 3.0, 46.0, 153.0], [x + 79.0, 46.0, 153.0], [x + 79.0, 46.0, 237.0], [x + 3.0, 46.0, 237.0]], TRAY);
        m.cyl([x + 88.0, 43.0, 195.0], Y, 5.0, 8.0, RUBBER, 16);
    }

    // Columna del frontal: la arista de arriba lleva el mismo rebaje que el marco del techo y la
    // esquina va cortada, así que ese corte tiene cuatro lados.
    let cut = [[525.0, 533.0, 25.8], [509.0, 550.0, 26.4], [478.0, 550.0, 0.0], [525.0, 502.0, 0.0]];
    m.hull(&[[475.0, 0.0, 0.0], [519.0, 0.0, 0.0], [525.0, 7.0, 0.0], [525.0, 7.0, 46.0], [519.0, 0.0, 46.0], [475.0, 0.0, 46.0], [475.0, 550.0, 0.0], [475.0, 550.0, 46.0], [509.0, 550.0, 46.0], [525.0, 533.0, 46.0], cut[0], cut[1], cut[2], cut[3]], CASE);
    // En ese corte va el botón de encendido, con su borde plateado.
    let mid = mul(cut.into_iter().fold([0.0; 3], add), 0.25);
    let mut n = unit(cross(sub(cut[1], cut[0]), sub(cut[2], cut[0])));
    if n[0] < 0.0 {
        n = mul(n, -1.0);
    }
    let button = cut.map(|c| add(add(mid, mul(sub(c, mid), 0.66)), mul(n, 0.3)));
    m.poly(&button, GLOSS);
    for i in 0..4 {
        let (a, b) = (button[i], button[(i + 1) % 4]);
        let t = unit(sub(b, a));
        m.obox(mul(add(a, b), 0.5), [t, cross(n, t), n], [dot(sub(b, a), t) / 2.0 + 0.8, 0.9, 0.5], paint([0.42, 0.44, 0.47], 0.5));
    }
    // USB-C, dos USB 3, dos USB 2, auriculares, micrófono, luz del disco y reinicio.
    let hole = paint([0.004; 3], 0.6);
    let tin = paint([0.10, 0.105, 0.115], 0.6);
    m.cube([525.0, 459.0, 19.5], [525.5, 463.0, 28.5], hole);
    for (y, c) in [(436.0, [0.01, 0.09, 0.42]), (411.0, [0.01, 0.09, 0.42]), (387.0, [0.012; 3]), (363.0, [0.012; 3])] {
        m.cube([525.0, y - 0.7, 16.3], [525.4, y + 6.7, 31.7], tin);
        m.cube([525.0, y, 17.0], [525.7, y + 6.0, 31.0], hole);
        m.cube([525.0, y + 3.2, 18.2], [526.1, y + 5.2, 29.8], paint(c, 0.4));
    }
    for y in [342.0, 320.0] {
        m.disc([525.3, y, 24.0], X, [1.8, 3.6], tin, tin, 24);
        m.disc([525.2, y, 24.0], X, [0.0, 1.9], hole, hole, 20);
    }
    m.cyl([525.0, 305.0, 24.0], X, 1.5, 0.8, paint([0.9, 0.05, 0.05], 0.2), 12);
    m.disc([525.3, 290.0, 24.0], X, [2.7, 3.7], tin, tin, 24);

    // Tapa de arriba del lado de la chapa, a ras de la columna, y el listón de debajo.
    m.hull(&both(&[[0.0, 513.0], [474.0, 513.0], [474.0, 550.0], [24.0, 550.0], [0.0, 521.0]], 0.0, 46.0), CASE);
    m.cube([0.0, 498.0, 0.8], [474.0, 511.8, 5.0], CASE);
    m.cube([0.0, 494.0, 4.0], [474.0, 516.0, 6.0], hole);
    // Chapa lateral con sus dos columnas de trapecios y, detrás, el filtro.
    let (left, right) = ([29.0, 76.0, 170.0, 456.0], [292.0, 76.0, 433.0, 456.0]);
    panel.plate([0.0, 0.0, 2.0], X, Y, [0.0, 48.0, 474.0, 496.5], 2.0, &[left, right], CASE);
    for h in [left, right] {
        panel.traps([h[0], h[1], 2.0], X, Y, [14, 25], [141.0 / 14.0, 380.0 / 25.0], 2.6, 2.0, CASE);
        let veil = Mat { c: [0.01; 3], led: -2.0, k: 0.0, gloss: 0.72 };
        g.quad([[h[0], h[1], 4.0], [h[2], h[1], 4.0], [h[2], h[3], 4.0], [h[0], h[3], 4.0]], veil);
    }

    // Rendija entre la columna y el cristal: baja por el frontal y sigue por el techo.
    m.traps([517.0, 8.0, 67.5], BACK, Y, [2, 58], [10.2, 9.0], 2.0, 1.6, EDGE);
    m.traps([22.0, 548.0, 67.5], BACK, X, [2, 50], [10.2, 9.6], 2.0, 1.6, EDGE);
    m.cube([478.0, 6.0, 67.0], [522.0, 520.0, 69.0], CASE);
    // En las dos esquinas dobla siguiendo el rebaje, sin llegar a hacer pico.
    for (a, b, n) in [([517.0, 531.0], [502.0, 548.0], 2), ([3.0, 529.0], [22.0, 548.0], 3)] {
        let (a, b) = ([a[0], a[1], 67.5], [b[0], b[1], 67.5]);
        let d = sub(b, a);
        m.traps(a, BACK, unit(d), [2, n], [10.2, dot(d, d).sqrt() / n as f32], 2.0, 1.6, EDGE);
    }
    m.prism(&[[0.0, 520.0], [522.0, 520.0], [522.0, 533.0], [508.0, 548.0], [18.0, 548.0], [0.0, 529.0]], 67.0, 69.0, CASE);

    // Marco del techo, caído hacia fuera por los tres lados y con las esquinas cortadas.
    m.hull(&[
        [506.0, 520.0, 68.0], [506.0, 550.0, 68.0], [509.0, 550.0, 68.0], [525.0, 533.0, 68.0], [525.0, 520.0, 68.0], [506.0, 520.0, 315.0], [506.0, 535.0, 315.0], [506.0, 550.0, 302.0],
        [509.0, 550.0, 302.0], [525.0, 533.0, 305.0], [525.0, 520.0, 307.0], [517.0, 533.0, 315.0], [517.0, 520.0, 315.0],
    ], CASE);
    m.hull(&[
        [20.0, 550.0, 46.0], [17.0, 550.0, 46.0], [0.0, 531.0, 46.0], [0.0, 500.0, 46.0], [20.0, 500.0, 46.0], [20.0, 500.0, 315.0], [20.0, 535.0, 315.0], [20.0, 550.0, 302.0],
        [17.0, 550.0, 302.0], [0.0, 531.0, 306.0], [0.0, 500.0, 315.0], [0.0, 520.0, 315.0], [9.0, 533.0, 315.0],
    ], CASE);
    m.hull(&[20.0, 506.0].map(|x| [[x, 521.0, 300.0], [x, 550.0, 300.0], [x, 550.0, 302.0], [x, 535.0, 315.0], [x, 521.0, 315.0]]).concat(), CASE);
    // Techo de cristal, con el borde impreso en negro y las esquinas en chaflán.
    let top = |x: f32, z: f32| [x, 548.6, z];
    m.poly(&[top(428.0, 69.0), top(506.0, 69.0), top(506.0, 302.0), top(428.0, 302.0)], GLOSS);
    m.poly(&[top(20.0, 69.0), top(50.0, 69.0), top(50.0, 302.0), top(20.0, 302.0)], GLOSS);
    for (z0, z1, zi) in [(69.0, 86.0, 112.0), (302.0, 284.0, 258.0)] {
        m.poly(&[top(50.0, z0), top(428.0, z0), top(428.0, z1), top(50.0, z1)], GLOSS);
        m.poly(&[top(50.0, z1), top(76.0, z1), top(50.0, zi)], GLOSS);
        m.poly(&[top(428.0, z1), top(402.0, z1), top(428.0, zi)], GLOSS);
    }
    // Bandeja del radiador bajo el cristal: tres huecos entre filas de ranuras largas.
    let mut holes = vec![[18.0, 146.0, 152.0, 252.0], [164.0, 146.0, 306.0, 252.0], [318.0, 146.0, 460.0, 252.0]];
    for z in [98.0, 110.0, 122.0, 264.0, 276.0] {
        holes.extend((0..5).map(|i| 18.0 + i as f32 * 90.0).map(|x| [x, z, x + 78.0, z + 5.5]));
    }
    m.plate([0.0, 486.5, 0.0], X, Z, [3.0, 66.0, 478.0, 300.0], 2.4, &holes, CASE);
    m.cube([3.0, 486.0, 62.0], [478.0, 521.0, 64.0], CASE);

    // Montante delantero con la arista rebajada, y las vigas donde apoya la puerta.
    m.hull(&[47.0, 520.0].map(|y| [[466.0, y, 302.0], [466.0, y, 315.0], [517.0, y, 315.0], [525.0, y, 307.0], [525.0, y, 302.0]]).concat(), CASE);
    m.cube([3.0, 494.0, 298.0], [466.0, 521.0, 311.0], CASE);
    m.cube([3.0, 40.0, 298.0], [466.0, 53.0, 311.0], CASE);
    m.cube([0.0, 47.0, 300.0], [7.0, 500.0, 312.0], CASE);
    // Puerta de cristal: canto verdoso, bisagras y tirador.
    let door = [[3.0, 49.0], [440.0, 49.0], [462.0, 71.0], [462.0, 518.0], [3.0, 518.0]];
    let rim = paint([0.030, 0.050, 0.052], 0.6);
    for i in 0..5 {
        let (a, b) = (door[i], door[(i + 1) % 5]);
        let (a, b) = ([a[0], a[1], 314.0], [b[0], b[1], 314.0]);
        let t = unit(sub(b, a));
        m.obox(mul(add(a, b), 0.5), [t, cross(Z, t), Z], [dot(sub(b, a), t) / 2.0, 0.8, 1.6], rim);
    }
    m.poly(&[[4.0, 50.0, 313.0], [15.0, 50.0, 313.0], [15.0, 517.0, 313.0], [4.0, 517.0, 313.0]], GLOSS);
    for y in [104.0, 456.0] {
        m.cube([-2.5, y - 25.0, 303.0], [5.0, y + 25.0, 317.0], RUBBER);
        m.cyl([-0.5, y - 25.0, 315.0], Y, 2.4, 50.0, METAL, 14);
    }
    m.cyl([450.0, 252.0, 314.0], Z, 9.0, 8.0, RUBBER, 32);
    m.cube([443.0, 251.0, 322.0], [457.0, 253.0, 322.5], METAL);

    // Frontal de cristal: banda de arriba, zócalo con el logotipo y ventana octogonal.
    let front = |z: f32, y: f32| [523.6, y, z];
    m.poly(&[front(69.0, 465.0), front(307.0, 465.0), front(307.0, 520.0), front(69.0, 520.0)], GLOSS);
    m.poly(&[front(69.0, 6.0), front(284.0, 6.0), front(307.0, 34.0), front(307.0, 62.0), front(69.0, 62.0)], GLOSS);
    for (z0, z1, zi) in [(69.0, 84.0, 110.0), (307.0, 292.0, 266.0)] {
        m.poly(&[front(z0, 62.0), front(z1, 62.0), front(z1, 465.0), front(z0, 465.0)], GLOSS);
        m.poly(&[front(z1, 62.0), front(zi, 62.0), front(z1, 88.0)], GLOSS);
        m.poly(&[front(z1, 465.0), front(zi, 465.0), front(z1, 439.0)], GLOSS);
    }
    let logo = paint([0.30, 0.31, 0.33], 0.1);
    m.label("thermaltake", [524.4, 27.0, 212.0], BACK, Y, 11.0, Face::Light, 62.0, 0.0, logo);
    m.tt([524.4, 27.0, 236.0], BACK, Y, 9.5, logo);
    // Chapa donde van atornillados los ventiladores, con sus columnas de ranuras y el soporte en cruz.
    let mut holes = vec![];
    for c in FRONT {
        holes.push([FZ - 80.0, c - 90.0, FZ + 80.0, c + 90.0]);
    }
    for z in [74.0, 84.0, 280.0, 290.0] {
        holes.extend((0..11).map(|i| 52.0 + i as f32 * 38.0).map(|y| [z, y, z + 5.0, y + 31.0]));
    }
    m.plate([476.0, 0.0, 0.0], Z, Y, [66.0, 40.0, 300.0, 486.0], 2.0, &holes, TRAY);
    for c in FRONT {
        for i in 0..4 {
            let a = (i as f32 + 0.5) / 4.0 * TAU;
            let d = [0.0, a.sin(), a.cos()];
            m.obox(add([473.0, c, FZ], mul(d, 68.0)), [X, d, cross(X, d)], [2.0, 44.0, 2.6], RUBBER);
        }
        m.cyl([471.0, c, FZ], X, 27.0, 4.0, RUBBER, 32);
        m.disc([470.8, c, FZ], LEFT, [0.0, 22.0], paint([0.05, 0.075, 0.06], 0.3), paint([0.05, 0.075, 0.06], 0.3), 32);
    }

    // Bandeja de la placa: hueco del procesador, tres pasos arriba y uno abajo.
    m.plate([0.0, 0.0, 93.5], X, Y, [3.0, 40.0, 251.0, 486.0], 3.0, &[[50.0, 435.0, 100.0, 457.0], [120.0, 435.0, 168.0, 457.0], [188.0, 435.0, 236.0, 457.0], [84.0, 302.0, 210.0, 420.0], [170.0, 50.0, 212.0, 66.0]], TRAY);
    // Paño en diagonal con los dos pasacables de goma.
    let (a, b) = ([251.0, 263.0, 93.5], [294.0, 263.0, 64.0]);
    let t = unit(sub(b, a));
    let n = cross(t, Y);
    let c = mul(add(a, b), 0.5);
    m.obox(c, [t, Y, n], [26.2, 223.0, 1.3], TRAY);
    for y in [181.0, 330.0] {
        let c = [c[0], y, c[2]];
        m.obox(c, [t, Y, n], [14.0, 70.0, 3.2], RUBBER);
        m.obox(c, [t, Y, n], [10.5, 65.0, 3.5], hole);
        m.obox(c, [t, Y, n], [0.7, 62.0, 3.9], EDGE);
        for i in -2..=2 {
            m.obox(add(c, [0.0, i as f32 * 24.0, 0.0]), [t, Y, n], [7.5, 0.7, 3.9], EDGE);
        }
    }
    // Zona de delante, más hundida: ventana ancha arriba, cuatro ventanas y columnas de ranuras.
    let mut holes = vec![[298.0, 418.0, 424.0, 462.0]];
    holes.extend([72.0, 152.0, 232.0, 322.0].map(|y| [326.0, y, 392.0, y + if y > 300.0 { 84.0 } else { 72.0 }]));
    for x in [300.0, 312.0, 398.0, 410.0] {
        holes.extend((0..9).map(|i| 72.0 + i as f32 * 38.0).map(|y| [x, y, x + 7.5, y + 31.0]));
    }
    m.plate([0.0, 0.0, 64.0], X, Y, [294.0, 40.0, 476.0, 486.0], 2.6, &holes, TRAY);

    // Trasera: rejilla del disco, conectores de la placa, ventilador, ranuras y hueco de la fuente.
    let vent = [14.0, 256.0, 92.0, 402.0];
    m.plate([1.5, 0.0, 0.0], Z, Y, [2.0, 40.0, 313.0, 516.0], 3.0, &[vent, [99.0, 262.0, 145.0, 420.0], [147.0, 309.0, 263.0, 423.0], [112.0, 96.0, 236.0, 259.0], [7.0, 50.0, 88.0, 196.0]], CASE);
    m.plate([-0.4, 0.0, 0.0], Z, Y, [vent[0] - 6.0, vent[1] - 6.0, vent[2] + 5.0, vent[3] + 6.0], 1.6, &[vent], EDGE);
    m.traps([0.0, vent[1], vent[0]], Z, Y, [6, 11], [13.0, 146.0 / 11.0], 2.6, 1.6, EDGE);
    m.cyl([0.0, 414.0, 53.0], LEFT, 4.5, 2.8, RUBBER, 18);
    m.traps([0.5, 309.0, 147.0], Z, Y, [9, 9], [116.0 / 9.0, 114.0 / 9.0], 2.6, 1.8, CASE);
    for (y, z) in [(306.0, 145.0), (306.0, 265.0), (426.0, 145.0), (426.0, 265.0), (490.0, 90.0), (490.0, 250.0), (204.0, 12.0), (204.0, 84.0), (46.0, 160.0), (46.0, 300.0)] {
        m.cyl([0.0, y, z], LEFT, 3.0, 1.6, METAL, 14);
    }
    // Conectores de la placa asomando por su chapa.
    m.plate([0.4, 0.0, 0.0], Z, Y, [99.0, 262.0, 145.0, 420.0], 1.0, &[], METAL);
    let mut port = |y: f32, z: f32, h: f32, w: f32, c: V3| {
        m.cube([-0.9, y, z], [0.0, y + h, z + w], STEEL);
        m.cube([-1.2, y + 1.0, z + 1.0], [-0.9, y + h - 1.0, z + w - 1.0], paint(c, 0.3));
    };
    port(400.0, 104.0, 13.0, 13.0, [0.10, 0.03, 0.16]);
    for y in [402.0, 392.0] {
        port(y, 122.0, 7.0, 15.0, [0.012; 3]);
    }
    port(374.0, 108.0, 6.0, 16.0, [0.012; 3]);
    port(362.0, 108.0, 6.0, 16.0, [0.012; 3]);
    for (y, c) in [(346.0, [0.01, 0.09, 0.42]), (336.0, [0.01, 0.09, 0.42]), (322.0, [0.45, 0.02, 0.02]), (312.0, [0.45, 0.02, 0.02])] {
        port(y, 108.0, 7.0, 15.0, c);
    }
    port(340.0, 126.0, 14.0, 16.0, [0.012; 3]);
    for (i, c) in [[0.02, 0.25, 0.45], [0.10, 0.45, 0.05], [0.50, 0.08, 0.15], [0.02; 3], [0.02; 3], [0.02; 3]].into_iter().enumerate() {
        let (y, z) = (298.0 - (i % 3) as f32 * 12.0, 112.0 + (i / 3) as f32 * 16.0);
        m.disc([-0.5, y, z], LEFT, [2.0, 4.2], paint(c, 0.4), paint(c, 0.4), 20);
        m.disc([-0.4, y, z], LEFT, [0.0, 2.1], hole, hole, 16);
    }
    // Ranuras de expansión: las libres con su tapa perforada, y las tres de la gráfica con su chapa.
    for i in 0..8 {
        let y = 96.0 + i as f32 * 20.4;
        m.cube([0.0, y - 1.5, 110.0], [3.0, y + 1.5, 238.0], CASE);
        m.cyl([0.0, y + 10.0, 244.0], LEFT, 3.6, 2.8, RUBBER, 16);
        if i < 5 {
            let holes: Vec<_> = (0..13).map(|k| 118.0 + k as f32 * 8.7).map(|z| [z, y + 5.5, z + 5.8, y + 15.0]).collect();
            m.plate([1.0, 0.0, 0.0], Z, Y, [112.0, y + 1.5, 236.0, y + 19.0], 1.2, &holes, EDGE);
        }
    }
    let holes: Vec<_> = (0..30).map(|k| (118.0 + (k % 15) as f32 * 7.6, 200.0 + (k / 15) as f32 * 11.0)).map(|(z, y)| [z, y, z + 4.6, y + 8.0]).collect();
    m.plate([0.2, 0.0, 0.0], Z, Y, [112.0, 196.0, 236.0, 246.0], 1.2, &holes, METAL);
    for (i, z) in [122.0, 148.0, 172.0, 196.0].into_iter().enumerate() {
        m.cube([-1.4, 236.0, z], [-0.4, 242.5, z + if i == 0 { 15.0 } else { 17.0 }], hole);
    }
    m.hull(&[[-0.8, 90.0, 256.0], [-0.8, 258.0, 256.0], [-0.8, 258.0, 290.0], [-0.8, 90.0, 290.0], [0.0, 86.0, 252.0], [0.0, 262.0, 252.0], [0.0, 262.0, 294.0], [0.0, 86.0, 294.0]], CASE);
}

/// MSI MPG B550 Gaming Plus, colocada sobre las medidas de su foto oficial, con la memoria y el M.2.
fn board(m: &mut Mesh) {
    let dark = paint([0.026, 0.028, 0.033], 0.45);
    let ink = paint([0.085, 0.09, 0.10], 0.1);
    m.cube([12.0, 112.0, 98.0], [256.0, 417.0, 100.0], PCB);
    // Por detrás, la chapa del zócalo.
    m.cube([106.0, 290.0, 96.6], [176.0, 358.0, 98.0], METAL);
    // Tapa de los conectores traseros, con sus nervios y el nombre.
    m.prism(&[[8.0, 263.0], [57.0, 261.0], [86.0, 295.0], [86.0, 385.0], [60.0, 420.0], [8.0, 420.0]], 100.0, 136.0, dark);
    for i in 0..5 {
        let x = 64.0 + i as f32 * 4.6;
        m.cube([x, 283.0 + i as f32 * 4.0, 136.0], [x + 2.4, 398.0 - i as f32 * 4.0, 138.0], METAL);
    }
    m.label("msi", [22.0, 380.0, 136.2], unit([0.95, -0.3, 0.0]), unit([0.3, 0.95, 0.0]), 16.0, Face::Black, 32.0, 0.0, ink);
    m.obox([34.0, 338.0, 136.1], [unit([1.0, 1.0, 0.0]), unit([-1.0, 1.0, 0.0]), Z], [30.0, 0.5, 0.2], METAL);
    // Disipador de arriba.
    m.prism(&[[75.6, 392.0], [166.5, 392.0], [178.0, 405.0], [166.5, 418.0], [87.0, 418.0], [71.0, 399.0]], 100.0, 130.0, dark);
    for i in 0..4 {
        let x = 84.0 + i as f32 * 7.0;
        m.obox([x, 406.0, 130.4], [unit([0.6, 0.8, 0.0]), unit([-0.8, 0.6, 0.0]), Z], [11.0, 1.4, 0.8], METAL);
    }
    m.label("MPG", [128.0, 401.0, 130.2], X, Y, 8.0, Face::Black, 27.0, 0.2, ink);
    // Condensadores: pequeños y negros, con una marca gris apenas visible en la tapa.
    let mut cap = |x: f32, y: f32| {
        m.cyl([x, y, 100.0], Z, 2.5, 6.0, RUBBER, 16);
        m.disc([x, y, 106.1], Z, [0.0, 2.1], paint([0.050, 0.052, 0.058], 0.4), paint([0.030, 0.031, 0.035], 0.4), 16);
    };
    for i in 0..9 {
        cap(91.0, 298.0 + i as f32 * 9.4);
        cap(96.0 + i as f32 * 8.0, 386.0);
    }
    for (x, y) in [(190.0, 346.0), (190.0, 337.0), (190.0, 310.0), (236.0, 384.0), (236.0, 376.0), (236.0, 280.0), (244.0, 280.0)] {
        cap(x, y);
    }
    // Bobinas de la alimentación, entre los disipadores y el procesador.
    for i in 0..8 {
        m.cube([80.5, 297.0 + i as f32 * 10.6, 100.0], [87.0, 304.5 + i as f32 * 10.6, 105.5], METAL);
    }
    // M2_1: el WD Blue SN550 bajo su chapa, pegado al procesador.
    m.cube([44.0, 246.0, 101.5], [126.0, 268.0, 104.0], paint([0.02, 0.06, 0.14], 0.3));
    m.prism(&[[44.0, 244.5], [166.0, 244.5], [181.0, 261.0], [172.0, 266.0], [30.0, 266.0], [30.0, 252.0]], 104.0, 110.0, dark);
    m.label("LIGHTNING GEN 4 M.2", [58.0, 252.0, 110.2], X, Y, 4.6, Face::Bold, 78.0, 0.0, ink);
    for x in [54.0, 167.0] {
        m.cyl([x, 256.0, 110.0], Z, 2.2, 0.8, METAL, 14);
    }
    // Ranuras de expansión: la primera, blindada.
    m.cube([53.0, 229.5, 100.0], [158.0, 238.5, 111.0], STEEL);
    m.cube([56.0, 233.0, 111.0], [143.0, 235.0, 111.4], RUBBER);
    for (y, x1) in [(191.0, 80.0), (170.0, 160.0), (130.0, 80.0)] {
        m.cube([53.0, y, 100.0], [x1, y + 7.0, 111.0], RUBBER);
        m.cube([56.0, y + 2.8, 111.0], [x1 - 3.0, y + 4.2, 111.3], METAL);
    }
    m.cyl([100.6, 196.5, 100.0], Z, 10.5, 3.0, STEEL, 32);
    m.cube([161.0, 138.0, 100.0], [171.0, 164.0, 104.0], METAL);
    // Chipset y, asomando por debajo, la luz de la placa.
    let chip = [[137.0, 220.0], [189.0, 168.5], [223.0, 155.0], [234.0, 164.0], [234.0, 226.0], [228.0, 233.0], [196.0, 233.0]];
    let glow = chip.map(|p| [185.0 + (p[0] - 185.0) * 1.05, 195.0 + (p[1] - 195.0) * 1.07]);
    m.prism(&glow, 100.0, 102.0, lit(Led::Board, 1.1));
    m.prism(&chip, 102.0, 114.0, dark);
    m.label("GAMING", [180.0, 203.0, 114.2], unit([0.85, -0.5, 0.0]), unit([0.5, 0.85, 0.0]), 8.0, Face::Black, 42.0, 0.0, ink);
    m.label("PLUS", [184.0, 189.0, 114.2], unit([0.85, -0.5, 0.0]), unit([0.5, 0.85, 0.0]), 8.0, Face::Black, 26.0, 0.0, ink);
    // Conectores: SATA, corriente de la placa y del procesador, y los de abajo.
    for y in [156.0, 174.0, 192.0] {
        m.cube([235.0, y, 100.0], [252.0, y + 15.0, 112.0], RUBBER);
    }
    m.cube([242.0, 291.0, 100.0], [252.0, 344.0, 112.0], RUBBER);
    m.cube([52.0, 408.0, 100.0], [70.0, 417.0, 112.0], RUBBER);
    for (x, w) in [(26.0, 12.0), (54.0, 10.0), (76.0, 10.0), (92.0, 16.0), (146.0, 13.0), (165.0, 13.0), (186.0, 22.0), (216.0, 9.0), (229.0, 12.0)] {
        m.cube([x, 114.0, 100.0], [x + w, 119.0, 108.0], RUBBER);
    }
    // Componentes sueltos.
    for i in 0..90 {
        let h = |k: f32| ((i as f32 * k).sin() * 43758.547).fract().abs();
        let (x, y) = (16.0 + 226.0 * h(12.98), if i % 3 == 0 { 268.0 + 14.0 * h(78.23) } else { 122.0 + 120.0 * h(78.23) });
        m.cube([x, y, 100.0], [x + 2.0 + 4.0 * h(3.7), y + 2.0 + 4.0 * h(9.1), 101.2 + 1.5 * h(5.3)], if i % 4 == 0 { STEEL } else { RUBBER });
    }
    // Cuatro ranuras de memoria y dos G.Skill Trident Z RGB en la segunda y la cuarta.
    for x in [196.6, 207.0, 217.0, 226.5] {
        m.cube([x - 3.6, 255.0, 100.0], [x + 3.6, 399.0, 106.0], RUBBER);
        for y in [255.0, 393.0] {
            m.cube([x - 3.0, y, 106.0], [x + 3.0, y + 6.0, 112.0], RUBBER);
        }
    }
    // Cada módulo lleva la barra de luz en el centro y dos chapas iguales, una vuelta respecto a la otra:
    // en media cara la chapa deja la barra al aire y en la otra media sube hasta arriba con dos ranuras.
    let brushed = paint([0.030, 0.031, 0.035], 0.75);
    for (x, led) in [(207.0, Led::Ram1), (226.5, Led::Ram2)] {
        m.cube([x - 0.7, 259.0, 104.0], [x + 0.7, 396.0, 120.0], PCB);
        m.hull(&[-1.9, 1.9].map(|d| [[x + d, 261.5, 128.0], [x + d, 393.5, 128.0], [x + d, 393.5, 143.0], [x + d, 392.0, 144.5], [x + d, 263.0, 144.5], [x + d, 261.5, 143.0]]).concat(), lit(led, 1.35));
        for s in [1.0, -1.0] {
            // `y` recorre el módulo desde el extremo de «G.SKILL», que en cada cara es el contrario.
            let at = |d: f32, y: f32, z: f32| [x + s * d, 327.5 + s * (y - 66.5), z];
            let mut slab = |yz: &[[f32; 2]], d0: f32, d1: f32, c: Mat| {
                let p: Vec<V3> = yz.iter().flat_map(|q| [at(d0, q[0], q[1]), at(d1, q[0], q[1])]).collect();
                m.hull(&p, c);
            };
            slab(&[[0.0, 109.0], [1.5, 107.5], [133.0, 107.5], [133.0, 135.0], [0.0, 135.0]], 1.0, 3.3, brushed);
            slab(&[[66.0, 134.5], [72.5, 145.0], [98.0, 145.0], [91.5, 134.5]], 1.0, 3.3, brushed);
            slab(&[[94.5, 134.5], [101.0, 145.0], [112.5, 145.0], [106.0, 134.5]], 1.0, 3.3, brushed);
            slab(&[[109.0, 134.5], [115.5, 145.0], [131.0, 145.0], [133.0, 142.5], [133.0, 134.5]], 1.0, 3.3, brushed);
            // Canto claro, junta central y rótulos.
            slab(&[[72.5, 144.7], [97.5, 144.7], [97.5, 145.4], [72.5, 145.4]], 1.8, 3.35, EDGE);
            slab(&[[62.5, 108.0], [65.5, 108.0], [65.5, 135.0], [62.5, 135.0]], 3.0, 3.6, METAL);
            let (u, n) = ([0.0, s, 0.0], 3.45);
            m.label("G.SKILL", at(2.05, 6.0, 137.4), u, Z, 4.6, Face::Black, 21.0, 0.15, RUBBER);
            m.label("TRIDENT", at(n, 74.0, 120.0), u, Z, 5.6, Face::Black, 30.0, 0.25, STEEL);
            m.label("Z", at(n, 105.0, 119.0), u, Z, 9.0, Face::Black, 10.0, 0.25, STEEL);
            m.label("RGB", at(n, 104.0, 112.5), u, Z, 4.0, Face::Black, 10.0, 0.25, STEEL);
        }
    }
    // Manojo de 24 cables: sale abierto del conector y se junta en el pasacables.
    for i in 0..12 {
        let y = 293.0 + i as f32 * 4.3;
        for z in [109.0, 113.0] {
            let k = (y - 317.0) * 0.45;
            m.tube(&[[250.0, y, z], [259.0, y + 1.0, z + 12.0], [268.0, 300.0 + k * 1.4, z + 16.0], [274.0, 276.0 + k * 0.7, z + 6.0], [276.0, 262.0 + k * 0.4, 94.0]], 1.7, CABLE);
        }
    }
    // Corriente del procesador por el paso de arriba, y el cable de datos del disco.
    for i in 0..4 {
        m.tube(&[[54.0 + i as f32 * 4.4, 415.0, 112.0], [54.0 + i as f32 * 4.4, 428.0, 116.0], [56.0 + i as f32 * 3.4, 442.0, 106.0], [56.0 + i as f32 * 3.0, 446.0, 90.0]], 1.8, CABLE);
    }
    m.tube(&[[252.0, 200.0, 107.0], [262.0, 203.0, 112.0], [274.0, 214.0, 106.0], [276.0, 222.0, 92.0]], 2.6, RUBBER);
    // Cable del ventilador trasero.
    m.tube(&[[24.0, 424.0, 150.0], [32.0, 436.0, 122.0], [110.0, 440.0, 104.0], [128.0, 446.0, 92.0]], 1.4, RUBBER);
}

/// Detrás de la bandeja: la fuente, la jaula con el disco, el repartidor de luces y los cables.
fn back(m: &mut Mesh) {
    // Corsair RM750, de pie en el suelo.
    let gold = paint([0.75, 0.55, 0.05], 0.2);
    m.cube([3.0, 48.0, 5.0], [163.0, 198.0, 91.0], paint([0.014, 0.0145, 0.017], 0.35));
    m.cube([18.0, 92.0, 4.3], [148.0, 154.0, 5.0], paint([0.028, 0.029, 0.033], 0.3));
    m.label("RM750", [130.0, 111.0, 4.2], LEFT, Y, 19.0, Face::Black, 84.0, 0.0, gold);
    m.label("CORSAIR", [130.0, 139.0, 4.2], LEFT, Y, 8.0, Face::Bold, 50.0, 0.0, INK);
    m.label("80 PLUS GOLD", [130.0, 98.0, 4.2], LEFT, Y, 5.5, Face::Bold, 50.0, 0.0, INK);
    // Su trasera: rejilla, enchufe e interruptor.
    m.mesh([1.5, 50.0, 7.0], Z, Y, [82.0, 146.0], 6.5, 1.8, METAL);
    m.cube([-0.8, 150.0, 26.0], [3.0, 178.0, 48.0], RUBBER);
    m.cube([-1.2, 155.0, 58.0], [3.0, 173.0, 70.0], RUBBER);
    // Conectores modulares.
    for (y, z, w) in [(60.0, 16.0, 22.0), (60.0, 46.0, 22.0), (84.0, 16.0, 22.0), (84.0, 46.0, 22.0), (108.0, 14.0, 60.0), (132.0, 14.0, 60.0), (160.0, 16.0, 26.0), (160.0, 50.0, 26.0)] {
        m.cube([163.0, y, z], [167.0, y + 12.0, z + w], RUBBER);
    }
    m.cube([172.0, 40.0, 10.0], [184.0, 54.0, 86.0], EDGE);
    // Jaula de discos: las dos ventanas dan a la placa y por este lado se ve el disco entero.
    m.plate([0.0, 0.0, 88.0], X, Y, [3.0, 300.0, 160.0, 414.0], 2.0, &[[20.0, 322.0, 68.0, 392.0], [92.0, 322.0, 140.0, 392.0]], TRAY);
    m.cube([3.0, 299.0, 14.0], [160.0, 301.0, 89.0], TRAY);
    m.cube([3.0, 412.5, 14.0], [160.0, 414.5, 89.0], TRAY);
    for y in [301.0, 408.5] {
        m.cube([4.0, y, 26.0], [160.0, y + 4.0, 42.0], RUBBER);
    }
    // Seagate Barracuda de 2 TB, copiado de su foto: tapa de acero, tornillos y su etiqueta.
    let steel = paint([0.30, 0.305, 0.315], 0.85);
    let px = |x: f32, y: f32, z: f32| [8.0 + (y - 20.0) / 2.86, 407.0 - (x - 162.0) / 2.84, z];
    m.cube([8.0, 306.0, 24.5], [155.0, 407.0, 44.0], paint([0.10, 0.104, 0.112], 0.6));
    m.hull(&[24.6, 23.0].map(|z| { let k = (24.6 - z) * 1.2; [px(176.0 + k, 22.0 + k, z), px(432.0 - k, 22.0 + k, z), px(446.0 - k, 40.0 + k, z), px(446.0 - k, 418.0 - k, z), px(430.0 - k, 438.0 - k, z), px(180.0 + k, 438.0 - k, z), px(163.0 + k, 418.0 - k, z), px(163.0 + k, 40.0 + k, z)] }).concat(), steel);
    m.disc(px(308.0, 190.0, 22.8), BACK, [47.0, 48.0], METAL, steel, 72);
    // El relieve en arco del cabezal.
    for i in 0..14 {
        let a = -1.75 + i as f32 / 13.0 * 1.95;
        let c = px(366.0 + 44.0 * a.cos(), 116.0 + 44.0 * a.sin(), 22.9);
        m.cyl(c, BACK, 5.0, 0.2, paint([0.20, 0.205, 0.215], 0.7), 18);
    }
    for (x, y) in [(176.0, 34.0), (434.0, 34.0), (172.0, 212.0), (438.0, 212.0), (176.0, 424.0), (434.0, 424.0), (232.0, 30.0)] {
        m.cyl(px(x, y, 23.0), BACK, 3.0, 0.7, METAL, 18);
        m.disc(px(x, y, 22.2), BACK, [0.0, 1.5], RUBBER, RUBBER, 12);
    }
    let mut tag = |pts: &[[f32; 2]], z: f32, c: Mat| m.poly(&pts.iter().map(|p| px(p[0], p[1], z)).collect::<Vec<_>>(), c);
    let (green, black, paper) = (paint([0.10, 0.46, 0.05], 0.2), paint([0.012; 3], 0.2), paint([0.62, 0.63, 0.63], 0.12));
    tag(&[[205.0, 104.0], [211.0, 98.0], [370.0, 98.0], [376.0, 104.0], [376.0, 406.0], [370.0, 412.0], [211.0, 412.0], [205.0, 406.0]], 22.7, paper);
    tag(&[[205.0, 140.0], [376.0, 140.0], [376.0, 215.0], [205.0, 215.0]], 22.6, black);
    tag(&[[205.0, 104.0], [211.0, 98.0], [370.0, 98.0], [376.0, 104.0], [376.0, 158.0], [340.0, 146.0], [290.0, 141.0], [240.0, 146.0], [205.0, 158.0]], 22.5, green);
    tag(&[[270.0, 196.0], [312.0, 196.0], [308.0, 203.0], [266.0, 203.0]], 22.5, green);
    tag(&[[268.0, 172.0], [290.0, 156.0], [318.0, 160.0], [306.0, 166.0], [292.0, 166.0], [276.0, 177.0]], 22.4, green);
    for i in 0..34 {
        let x = 210.0 + i as f32 * 3.4;
        tag(&[[x, 268.0], [x + 1.0 + (i % 3) as f32 * 0.7, 268.0], [x + 1.0 + (i % 3) as f32 * 0.7, 275.0], [x, 275.0]], 22.6, black);
    }
    for i in 0..100 {
        if (i * i * 7 + i * 3) % 5 < 2 || matches!(i, 0 | 1 | 10 | 11 | 8 | 9 | 18 | 19 | 80 | 81 | 90 | 91) {
            let (x, y) = (330.0 + (i % 10) as f32 * 3.8, 218.0 + (i / 10) as f32 * 3.8);
            tag(&[[x, y], [x + 3.6, y], [x + 3.6, y + 3.6], [x, y + 3.6]], 22.6, black);
        }
    }
    let mut write = |s: &str, x: f32, y: f32, h: f32, w: f32, f: Face, c: Mat| m.label(s, px(x, y, 22.3), DOWN, LEFT, h / 2.84, f, w / 2.84, 0.0, c);
    write("SEAGATE", 264.0, 122.0, 9.0, 74.0, Face::Bold, INK);
    write("BARRACUDA", 256.0, 192.0, 7.0, 70.0, Face::Bold, INK);
    write("2TB", 210.0, 234.0, 14.0, 34.0, Face::Black, black);
    write("BarraCuda", 210.0, 252.0, 11.0, 76.0, Face::Bold, black);
    write("ST2000DM008", 210.0, 266.0, 7.0, 64.0, Face::Bold, black);
    // Repartidor de luces de la caja.
    m.cube([172.0, 304.0, 86.0], [208.0, 384.0, 89.0], PCB);
    for y in [312.0, 336.0, 360.0] {
        m.cube([198.0, y, 80.0], [208.0, y + 12.0, 86.0], paint([0.6; 3], 0.2));
    }
    // Cables: placa, procesador, gráfica, disco (corriente y datos), ventiladores y frontal.
    let mut run = |pts: &[V3], r: f32, n: usize, m_: Mat| {
        for i in 0..n {
            let o = i as f32 * r * 1.9;
            let p: Vec<V3> = pts.iter().map(|q| [q[0] + o * 0.5, q[1] + o, q[2]]).collect();
            m.tube(&p, r, m_);
        }
    };
    run(&[[167.0, 112.0, 40.0], [190.0, 112.0, 40.0], [240.0, 150.0, 50.0], [272.0, 220.0, 62.0], [276.0, 256.0, 92.0]], 3.4, 4, CABLE);
    run(&[[167.0, 164.0, 26.0], [186.0, 170.0, 30.0], [222.0, 260.0, 50.0], [224.0, 400.0, 66.0], [170.0, 432.0, 74.0], [90.0, 440.0, 76.0], [60.0, 444.0, 92.0]], 3.0, 2, CABLE);
    run(&[[167.0, 64.0, 28.0], [186.0, 60.0, 36.0], [196.0, 58.0, 60.0], [192.0, 56.0, 94.0]], 4.4, 2, RUBBER);
    run(&[[167.0, 166.0, 62.0], [182.0, 200.0, 52.0], [190.0, 270.0, 40.0], [180.0, 330.0, 34.0], [155.0, 336.0, 34.0]], 2.4, 2, RUBBER);
    run(&[[155.0, 380.0, 34.0], [176.0, 392.0, 34.0], [232.0, 380.0, 50.0], [252.0, 280.0, 62.0], [270.0, 230.0, 74.0], [276.0, 222.0, 92.0]], 2.6, 1, RUBBER);
    for (i, y) in [316.0, 340.0, 364.0].into_iter().enumerate() {
        let k = i as f32 * 6.0;
        run(&[[208.0, y, 83.0], [228.0, y + 4.0, 74.0], [262.0, 432.0 + k, 70.0], [340.0, 466.0 + k * 0.5, 50.0], [440.0, 455.0 + k, 54.0]], 1.5, 1, RUBBER);
    }
    run(&[[436.0, 420.0, 40.0], [426.0, 330.0, 42.0], [418.0, 180.0, 46.0], [380.0, 82.0, 52.0], [290.0, 56.0, 58.0], [222.0, 72.0, 76.0], [214.0, 104.0, 92.0]], 2.4, 4, RUBBER);
}

/// Lian Li Galahad II Trinity de 360: radiador arriba, tres ventiladores, bomba y tubos.
fn cooler(m: &mut Mesh, g: &mut Mesh) {
    radiator(m, g);
    pump(m);
    // Las dos pletinas que la sujetan a la placa.
    for y in [281.5, 367.0] {
        m.cube([107.0, y - 4.0, 106.0], [176.0, y + 4.0, 110.0], RUBBER);
        for x in [112.0, 171.0] {
            m.cyl([x, y, 110.0], Z, 2.8, 3.5, RUBBER, 16);
        }
    }
    // Los dos tubos: salen de la bomba, bajan por delante de la memoria y suben al radiador.
    for (dy, dz) in [(0.0, 0.0), (-15.0, 5.0)] {
        m.tube(
            &[[182.0, 322.0 + dy, 132.0], [196.0, 306.0 + dy, 156.0], [222.0, 280.0 + dy, 174.0 + dz], [276.0, 268.0 + dy, 186.0 + dz], [345.0, 298.0 + dy, 196.0 + dz], [410.0, 372.0 + dy, 198.0 + dz], [450.0, 432.0 + dy * 0.5, 196.0 + dz * 3.0], [458.0, 458.0, 192.0 + dz * 4.0]],
            7.4,
            paint([0.030, 0.031, 0.036], 0.25),
        );
    }
    m.obox([376.0, 326.0, 200.0], [unit([0.7, 0.72, 0.0]), unit([-0.72, 0.7, 0.0]), Z], [4.0, 17.0, 10.0], RUBBER);
}

fn radiator(m: &mut Mesh, g: &mut Mesh) {
    m.cube([70.0, 456.0, 141.0], [92.0, 484.0, 259.0], CASE);
    m.cube([428.0, 456.0, 141.0], [470.0, 484.0, 259.0], CASE);
    m.cube([92.0, 456.0, 141.0], [428.0, 484.0, 145.0], CASE);
    m.cube([92.0, 456.0, 255.0], [428.0, 484.0, 259.0], CASE);
    for i in 0..84 {
        let x = 92.0 + i as f32 * 4.0;
        m.cube([x, 458.0, 145.0], [x + 0.8, 482.0, 255.0], METAL);
    }
    for (x, led) in [(140.0, Led::Top1), (260.0, Led::Top2), (380.0, Led::Top3)] {
        m.fan([x, 443.0, 200.0], DOWN, 120.0, Kind::Radiator, Some(led), 0.9, g);
    }
    m.label("LIAN LI", [243.0, 466.5, 259.2], X, Y, 7.0, Face::Black, 36.0, 0.1, METAL);
}

/// Bomba: dos anillos de luz y la tapa de espejo.
fn pump(m: &mut Mesh) {
    let c = [141.5, 324.0, 0.0];
    let at = |z: f32| [c[0], c[1], z];
    // Base de cobre, bloque negro de esquinas cortadas y el anillo hueco que se ilumina entero.
    m.cube([116.0, 299.0, 100.0], [167.0, 349.0, 107.0], paint([0.42, 0.17, 0.08], 0.8));
    let block: Vec<[f32; 2]> = [[-32.0, -22.0], [-22.0, -32.0], [22.0, -32.0], [32.0, -22.0], [32.0, 22.0], [22.0, 32.0], [-22.0, 32.0], [-32.0, 22.0]].iter().map(|p| [c[0] + p[0], c[1] + p[1]]).collect();
    m.prism(&block, 107.0, 134.0, CASE);
    m.wall(at(134.0), Z, [33.0, 35.5], 5.0, 1.0, CASE, 64);
    let ring = lit(Led::Pump, 1.35);
    m.wall(at(139.0), Z, [35.0, 36.0], 2.0, 1.0, ring, 64);
    m.wall(at(141.0), Z, [36.0, 36.0], 15.0, 1.0, ring, 64);
    m.wall(at(156.0), Z, [36.0, 34.6], 3.4, 1.0, ring, 64);
    m.wall(at(159.4), Z, [34.6, 31.5], 1.6, 1.0, ring, 64);
    m.disc(at(161.0), Z, [PUMP_HOLE, 31.5], ring, ring, 64);
    // El hueco de espejo: el pozo sin fondo lo calcula el sombreador a partir de esta tapa.
    m.disc(at(160.4), Z, [0.0, PUMP_HOLE], Mat { gloss: 2.0, ..ring }, Mat { gloss: 2.0, ..ring }, 64);
    for dy in [0.0, -15.0] {
        m.cyl([174.0, 322.0 + dy, 132.0], X, 8.5, 10.0, METAL, 20);
    }
}

/// Gigabyte RTX 4070 GAMING OC, con el soporte iluminado de debajo y sus cables.
/// La planta sale de la foto oficial de la chapa trasera y el costado, de fotos de la tarjeta montada.
fn card(m: &mut Mesh) {
    let shroud = paint([0.020, 0.021, 0.025], 0.45);
    let plate = paint([0.17, 0.18, 0.195], 0.65);
    let line = paint([0.070, 0.075, 0.083], 0.4);
    let copper = paint([0.13, 0.055, 0.028], 0.7);
    // Placa de circuito, contactos y aletas. Los tubos de cobre van por dentro: se ven entre las
    // aletas (que llegan a y 241 y z 233), pero nunca asoman por encima.
    m.cube([8.0, 238.0, 112.0], [186.0, 240.0, 232.0], paint([0.010, 0.012, 0.011], 0.3));
    m.cube([56.0, 232.0, 108.0], [140.0, 236.0, 124.0], paint([0.40, 0.29, 0.10], 0.7));
    for i in 0..118 {
        let x = 12.0 + i as f32 * 2.5;
        m.cube([x, 210.0, 126.0], [x + 0.8, if x > 184.0 { 241.0 } else { 237.0 }, 233.0], EDGE);
    }
    for z in [141.0, 157.0, 190.0, 206.0, 222.0] {
        m.tube(&[[170.0, 233.0, z], [196.0, 237.2, z], [222.0, 237.2, z], [240.0, 233.0, z]], 2.6, copper);
    }
    // Los tubos que se adivinan junto al conector y al final.
    for (x0, x1) in [(112.0, 128.0), (158.0, 180.0), (284.0, 300.0)] {
        for y in [217.0, 226.0] {
            m.tube(&[[x0, y, 224.0], [(x0 + x1) / 2.0, y, 229.4], [x1, y, 224.0]], 2.4, copper);
        }
    }
    // Chapa trasera gris, con la ventana del final y la muesca del conector.
    let (win, notch) = ([184.0, 135.0, 286.0, 229.0], [125.0, 227.5, 179.0, 240.0]);
    m.plate([0.0, 244.0, 0.0], X, Z, [8.0, 124.0, 308.0, 237.0], 2.0, &[win, notch, [0.0, 120.0, 20.0, 127.0]], plate);
    for (x, z, sx, sz) in [(win[0], win[1], 1.0, 1.0), (win[2], win[1], -1.0, 1.0), (win[0], win[3], 1.0, -1.0), (win[2], win[3], -1.0, -1.0), (notch[0], notch[1] + 9.5, 7.0 / 9.0, -1.0), (notch[2], notch[1] + 9.5, -7.0 / 9.0, -1.0)] {
        m.hull(&[243.0, 245.0].map(|y| [[x, y, z], [x + 9.0 * sx, y, z], [x, y, z + 9.0 * sz]]).concat(), plate);
    }
    // Marco negro rebajado de la ventana.
    for (a, b) in [([win[0], win[1]], [win[2], win[1] + 1.5]), ([win[0], win[3] - 1.5], [win[2], win[3]]), ([win[0], win[1]], [win[0] + 1.5, win[3]]), ([win[2] - 1.5, win[1]], [win[2], win[3]])] {
        m.cube([a[0], 241.0, a[1]], [b[0], 244.6, b[1]], RUBBER);
    }
    // Dibujo grabado: las líneas en diagonal y el haz que dobla hacia la ventana. En píxeles de la foto.
    let px = |x: f32, y: f32| [8.0 + (x - 230.0) / 1.967, 245.1, 237.0 - (523.0 - y) / 1.967];
    let mut trace = |pts: &[[f32; 2]], w: f32| {
        for q in pts.windows(2) {
            let (a, b) = (px(q[0][0], q[0][1]), px(q[1][0], q[1][1]));
            let t = unit(sub(b, a));
            m.obox(mul(add(a, b), 0.5), [t, Y, cross(t, Y)], [dot(sub(b, a), t) / 2.0, 0.12, w], line);
        }
    };
    for i in 0..8 {
        let k = i as f32 * 6.0;
        trace(&[[482.0 - k * 1.5, 303.0], [500.0 - k * 0.6, 318.0 + k], [572.0, 318.0 + k]], 0.55);
    }
    trace(&[[388.0, 303.0], [556.0, 470.0]], 0.9);
    trace(&[[232.0, 320.0], [372.0, 320.0], [540.0, 488.0], [480.0, 488.0], [462.0, 472.0], [232.0, 472.0]], 0.6);
    trace(&[[232.0, 438.0], [262.0, 406.0], [428.0, 406.0], [486.0, 462.0]], 0.6);
    trace(&[[400.0, 303.0], [470.0, 374.0]], 0.45);
    for (x0, x1) in [(275.0, 335.0), (339.0, 392.0), (396.0, 452.0)] {
        let (a, b) = (px(x0, 513.0), px(x1, 517.5));
        m.cube([a[0], 244.6, a[2]], [b[0], 245.3, b[2]], RUBBER);
    }
    for (x0, x1) in [(596.0, 640.0), (648.0, 704.0), (712.0, 760.0)] {
        let (a, b) = (px(x0, 308.0), px(x1, 311.0));
        m.cube([a[0], 244.6, a[2]], [b[0], 245.2, b[2]], line);
    }
    m.label("GIGABYTE", add(px(277.0, 400.0), [0.0, 0.1, 0.0]), X, BACK, 11.0, Face::Black, 69.0, 0.0, INK);
    m.label("GEFORCE RTX", add(px(253.0, 443.0), [0.0, 0.1, 0.0]), X, BACK, 11.0, Face::Bold, 91.5, 0.0, INK);
    for (x, y) in [(338.0, 340.0), (471.0, 340.0), (338.0, 456.0), (471.0, 456.0)] {
        let c = px(x, y);
        m.disc(c, Y, [0.0, 4.6], RUBBER, line, 24);
        m.cyl(c, Y, 3.0, 1.0, STEEL, 20);
    }
    for (x, y) in [(290.0, 312.0), (272.0, 398.0), (290.0, 497.0), (565.0, 313.0), (566.0, 402.0), (563.0, 498.0), (793.0, 326.0), (793.0, 500.0), (373.0, 313.0)] {
        let c = px(x, y);
        m.cyl(c, Y, 2.0, 0.5, METAL, 14);
        m.disc(add(c, [0.0, 0.6, 0.0]), Y, [0.0, 0.9], RUBBER, RUBBER, 10);
    }

    // Costado: la pestaña con «GEFORCE RTX», el canto gris y el arco negro del conector.
    let side = |p: &[[f32; 2]], z0: f32, z1: f32| -> Vec<V3> { p.iter().flat_map(|q| [[q[0], q[1], z0], [q[0], q[1], z1]]).collect() };
    m.hull(&side(&[[8.0, 230.0], [104.0, 230.0], [120.0, 243.5], [8.0, 243.5]], 234.0, 237.4), shroud);
    m.label("GEFORCE RTX", [11.0, 232.4, 237.6], X, Y, 8.6, Face::Bold, 86.0, 0.0, paint([0.50, 0.49, 0.48], 0.1));
    m.hull(&side(&[[112.0, 236.0], [118.0, 246.6], [172.0, 246.6], [180.0, 238.0], [172.0, 238.0], [120.0, 236.0]], 223.0, 228.0), shroud);
    m.cube([179.0, 241.5, 234.0], [308.0, 245.0, 237.4], plate);
    // Carcasa: baja oscura, con sus rayas en diagonal y sus líneas largas.
    m.hull(&side(&[[8.0, 194.0], [185.0, 194.0], [166.0, 211.0], [8.0, 211.0]], 229.0, 236.6), shroud);
    for i in 0..4 {
        let x = 32.0 + i as f32 * 8.5;
        m.hull(&side(&[[x, 211.4], [x + 5.0, 211.4], [x + 15.0, 197.0], [x + 10.0, 197.0]], 236.0, 237.8), EDGE);
    }
    for (y, x0, x1) in [(207.5, 74.0, 164.0), (204.0, 78.0, 160.0), (200.5, 82.0, 160.0)] {
        m.cube([x0, y, 236.0], [x1, y + 1.0, 237.0], RUBBER);
    }
    // Y el panel gris del final, con el logotipo que se ilumina.
    m.hull(&side(&[[186.0, 194.6], [299.0, 194.6], [299.0, 210.5], [167.0, 212.0]], 230.0, 237.6), paint([0.085, 0.088, 0.098], 0.7));
    m.cube([218.0, 195.8, 237.5], [286.0, 208.6, 237.9], paint([0.020, 0.021, 0.025], 0.8));
    m.label("GIGABYTE", [221.5, 197.6, 238.1], X, Y, 9.2, Face::Black, 61.0, 0.0, lit(Led::GpuLogo, 2.0));
    for i in 0..4 {
        let y = 196.0 + i as f32 * 4.0;
        m.cube([299.0, y, 228.0], [307.0, y + 2.4, 236.4], EDGE);
    }
    // Remate gris del extremo.
    m.cube([306.6, 196.0, 124.0], [308.4, 245.0, 237.4], plate);
    for (y, z) in [(236.0, 134.0), (236.0, 226.0), (206.0, 226.0)] {
        m.cyl([308.4, y, z], X, 2.2, 0.6, METAL, 14);
    }
    m.cube([8.0, 194.0, 123.0], [10.0, 238.0, 236.0], shroud);
    // Cara de abajo, con sus tres ventiladores de buje plateado.
    for (x, w) in [(59.0, 51.0), (158.0, 48.0), (257.0, 51.0)] {
        let (c, zc) = ([x, 195.0, 180.0], 180.0);
        m.frame(c, DOWN, &|a: V3| (w / a[0].abs().max(1e-4)).min(57.0 / a[2].abs().max(1e-4)), 46.5, 1.5, shroud);
        m.wall([x, 195.0, zc], Y, [46.5, 46.5], 14.0, -1.0, shroud, 48);
        m.disc([x, 194.2, zc], DOWN, [43.6, 46.6], lit(Led::GpuFans, 0.9), lit(Led::GpuFans, 1.3), 64);
        for b in 0..11 {
            let at = |r: f32, a: f32, y: f32| [x + r * a.cos(), y, zc + r * a.sin()];
            let a = b as f32 / 11.0 * TAU;
            for s in 0..4 {
                let (r0, r1) = (15.0 + s as f32 * 7.0, 22.0 + s as f32 * 7.0);
                let (t0, t1) = (a + s as f32 * 0.13, a + (s + 1) as f32 * 0.13);
                m.quad([at(r0, t0, 199.0), at(r1, t1, 199.0), at(r1, t1 + 0.44, 205.0), at(r0, t0 + 0.50, 205.0)], paint([0.030, 0.031, 0.035], 0.6));
            }
        }
        m.cyl([x, 196.0, zc], Y, 16.6, 8.0, METAL, 40);
        m.disc([x, 195.8, zc], DOWN, [0.0, 16.4], paint([0.50, 0.51, 0.53], 0.9), paint([0.30, 0.31, 0.33], 0.9), 40);
        m.label("GIGABYTE", [x - 13.0, 195.6, zc - 2.0], X, Z, 4.4, Face::Black, 26.0, 0.0, RUBBER);
    }
    holder(m);
    // Corriente: el adaptador entra por la muesca y bajan dos mangueras grises hasta sus enchufes.
    m.cube([134.0, 230.0, 226.0], [156.0, 240.0, 243.0], paint([0.11, 0.113, 0.125], 0.25));
    for (i, x) in [139.0, 151.0].into_iter().enumerate() {
        let (z, d) = (i as f32 * 5.0, i as f32 * 8.0);
        m.tube(&[[x, 235.0, 241.0], [x - 1.0, 236.0, 255.0], [x - 8.0, 220.0, 266.0 + z], [x - 18.0, 170.0, 266.0 + z], [x - 26.0 + d, 118.0, 262.0 + z]], 5.0, CABLE);
        m.hull(&[[-9.0, 120.0], [-6.0, 124.0], [6.0, 124.0], [9.0, 120.0], [9.0, 94.0], [-9.0, 94.0]].iter().flat_map(|p| [[x - 26.0 + d + p[0], p[1], 256.0 + z], [x - 26.0 + d + p[0], p[1], 268.0 + z]]).collect::<Vec<_>>(), paint([0.11, 0.113, 0.125], 0.25));
        m.tube(&[[x - 26.0 + d, 95.0, 262.0 + z], [x - 26.0 + d, 66.0, 256.0], [x - 6.0, 50.0, 220.0], [x + 34.0, 48.0, 150.0], [186.0 + d, 60.0, 98.0]], 4.6, RUBBER);
    }
}

/// Cooler Master ELV8: pletina vertical con la línea de luz, la ranura y el tope que sujeta la gráfica.
fn holder(m: &mut Mesh) {
    let bar = paint([0.018, 0.019, 0.023], 0.35);
    m.cube([1.0, 148.0, 226.0], [11.0, 200.0, 230.0], bar);
    m.prism(&[[12.0, 160.0], [52.0, 160.0], [56.0, 164.0], [296.0, 164.0], [305.0, 170.0], [305.0, 181.0], [12.0, 181.0]], 230.0, 236.0, bar);
    m.prism(&[[172.0, 181.0], [176.0, 181.0], [180.0, 188.0], [176.0, 192.0]], 230.0, 236.0, bar);
    m.cube([176.0, 187.5, 230.0], [305.0, 192.0, 236.0], bar);
    m.cube([299.0, 181.0, 230.0], [305.0, 188.0, 236.0], bar);
    m.cube([279.0, 181.0, 214.0], [296.0, 194.0, 230.0], bar);
    m.cyl([289.0, 185.0, 236.0], Z, 5.2, 4.0, RUBBER, 24);
    let hex: Vec<V3> = (0..6).map(|i| (i as f32 * TAU / 6.0 + 0.5236).sin_cos()).map(|(s, c)| [32.0 + 8.0 * c, 171.0 + 6.5 * s, 236.2]).collect();
    for i in 0..6 {
        let (a, b) = (hex[i], hex[(i + 1) % 6]);
        let d = unit(sub(b, a));
        m.obox(mul(add(a, b), 0.5), [d, cross(Z, d), Z], [dot(sub(b, a), d) / 2.0 + 0.4, 0.5, 0.2], INK);
    }
    m.cube([50.0, 173.0, 236.0], [294.0, 176.0, 237.6], lit(Led::Holder, 1.7));
}

/// El Funko Pop de BB-8 (n.º 61) que vive en el suelo de la caja: unos 8 cm sin las antenas.
fn droid(m: &mut Mesh, at: V3) {
    let white = paint([0.78, 0.76, 0.71], 0.35);
    let orange = paint([0.80, 0.27, 0.03], 0.35);
    let grey = paint([0.27, 0.28, 0.30], 0.4);
    let silver = paint([0.44, 0.45, 0.47], 0.6);
    let black = paint([0.008; 3], 0.9);
    // Mira hacia el cristal, un poco girado hacia la trasera, como lo tienes puesto.
    let f = unit([-0.62, 0.0, 0.78]);
    let s = cross(Y, f);
    let up = |y: f32| add(at, [0.0, y, 0.0]);
    // Peana negra de Funko, en dos escalones y con el nombre en el canto.
    m.wall(up(-3.0), Y, [24.0, 23.5], 4.5, 1.0, RUBBER, 48);
    m.wall(up(1.5), Y, [23.5, 20.0], 1.5, 1.0, EDGE, 48);
    m.wall(up(3.0), Y, [19.0, 17.5], 3.5, 1.0, RUBBER, 48);
    m.disc(up(3.0), Y, [18.0, 20.5], RUBBER, RUBBER, 48);
    m.disc(up(6.5), Y, [0.0, 17.5], RUBBER, RUBBER, 48);
    for (t, y, w) in [("STAR", 1.3, 13.0), ("WARS", -2.4, 13.0)] {
        m.label(t, add(up(y), add(mul(f, 24.4), mul(s, -w / 2.0))), s, Y, 3.2, Face::Black, w, 0.0, INK);
    }
    // Cuerpo: cada disco es un aro naranja con el centro blanco y plata.
    let discs = [f, mul(f, -1.0), s, mul(s, -1.0), Y];
    m.ball(up(22.0), 18.0, 1.0, |n| {
        let (d, c) = discs.iter().map(|c| (dot(*c, n), *c)).fold((-1.0, Y), |a, b| if b.0 > a.0 { b } else { a });
        let w = if c[1] > 0.5 { f } else { Y };
        let a = dot(n, w).atan2(dot(n, cross(w, c)));
        if d > 0.955 {
            silver
        } else if d > 0.895 {
            if (a * 1.5).sin().abs() < 0.45 { grey } else { white }
        } else if d > 0.735 {
            if (a * 2.0 + 0.8).sin().abs() < 0.13 { white } else { orange }
        } else if d > 0.715 {
            grey
        } else {
            white
        }
    });
    // Cabeza: aro gris, banda blanca con sus líneas naranjas y casquete.
    for (y, h, r0, r1, c) in [
        (38.0, 2.4, 12.5, 15.6, silver), (40.4, 1.0, 15.9, 16.2, orange), (41.4, 0.6, 16.0, 16.0, grey), (42.0, 6.6, 16.2, 16.0, white), (48.6, 1.2, 16.1, 15.9, orange),
        (49.8, 2.6, 15.6, 14.8, silver), (52.4, 0.8, 14.8, 14.4, white), (53.2, 1.2, 14.4, 13.2, orange), (54.4, 2.2, 13.2, 10.0, white), (56.6, 1.2, 10.0, 6.0, white),
    ] {
        m.wall(up(y), Y, [r0, r1], h, 1.0, c, 48);
    }
    m.disc(up(57.8), Y, [0.0, 6.1], white, white, 32);
    m.disc(up(57.9), Y, [2.4, 3.4], grey, grey, 24);
    // Ojo grande, ojo pequeño y las dos antenas.
    let eye = add(up(47.4), mul(f, 14.2));
    m.disc(add(eye, mul(f, 2.0)), f, [4.0, 5.0], silver, grey, 28);
    m.ball(eye, 4.3, 0.98, |_| black);
    let small = add(add(up(44.6), mul(f, 14.0)), mul(s, 7.2));
    m.ball(small, 1.9, 0.98, |_| black);
    m.cyl(add(up(56.0), mul(s, -3.0)), Y, 0.55, 15.0, STEEL, 10);
    m.cyl(add(up(69.0), mul(s, -3.0)), Y, 0.8, 2.6, black, 10);
    m.cyl(add(up(56.0), mul(s, -5.4)), Y, 0.4, 6.5, STEEL, 8);
}

#[cfg(test)]
mod portrait;

// ------------------------------------------------------------------ cámara

const CENTRE: V3 = [262.0, 272.0, 165.0];
const FOV: f32 = 0.52;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

impl Default for Camera {
    /// Como se ve al sentarse al lado: el cristal de lado y un poco del frontal.
    fn default() -> Camera {
        Camera { yaw: 0.50, pitch: 0.17, zoom: 1.0 }
    }
}

impl Camera {
    pub fn turn(&mut self, d: Vec2) {
        self.yaw = (self.yaw - d.x * 0.008 + PI).rem_euclid(TAU) - PI;
        self.pitch = (self.pitch + d.y * 0.006).clamp(-0.35, 1.35);
    }
    pub fn scale(&mut self, k: f32) {
        self.zoom = (self.zoom * k).clamp(0.7, 3.2);
    }
    /// ¿Se está mirando el lado de la chapa?
    pub fn behind(&self) -> bool {
        self.yaw.cos() < -0.1
    }
    /// Posición y ejes: derecha, arriba y hacia dónde mira.
    fn frame(&self) -> (V3, V3, V3, V3) {
        let out = [self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos()];
        let f = mul(out, -1.0);
        let r = unit(cross(f, Y));
        (add(CENTRE, mul(out, 1430.0 / self.zoom)), r, cross(r, f), f)
    }
    fn matrix(&self, aspect: f32) -> [f32; 16] {
        let (e, r, u, f) = self.frame();
        let t = 1.0 / (FOV / 2.0).tan();
        let (near, far) = (60.0, 4000.0);
        let (a, b) = ((far + near) / (near - far), 2.0 * far * near / (near - far));
        let (sx, sy) = (t / aspect, t);
        [
            r[0] * sx, u[0] * sy, -f[0] * a, f[0], r[1] * sx, u[1] * sy, -f[1] * a, f[1], r[2] * sx, u[2] * sy, -f[2] * a, f[2],
            -dot(r, e) * sx, -dot(u, e) * sy, dot(f, e) * a + b, -dot(f, e),
        ]
    }
    /// La luz que hay bajo el ratón, la más cercana a la cámara.
    pub fn pick(&self, r: Rect, at: Pos2) -> Option<Led> {
        let (e, right, up, f) = self.frame();
        let t = (FOV / 2.0).tan();
        let (x, y) = ((at.x - r.center().x) / (r.height() / 2.0) * t, (r.center().y - at.y) / (r.height() / 2.0) * t);
        let d = unit(add(f, add(mul(right, x), mul(up, y))));
        let hit = |l: Led| {
            let (lo, hi) = l.bounds();
            let (mut t0, mut t1) = (0.0f32, f32::MAX);
            for i in 0..3 {
                let (a, b) = ((lo[i] - e[i]) / d[i], (hi[i] - e[i]) / d[i]);
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
            (t0 <= t1).then_some((t0, l))
        };
        Led::ALL.into_iter().filter_map(hit).min_by(|a, b| a.0.total_cmp(&b.0)).map(|h| h.1)
    }
}

// ------------------------------------------------------------------ dibujo

const VERT: &str = r#"#version 330 core
layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec3 c; layout(location=3) in vec3 m;
uniform mat4 u_mvp; out vec3 vp; out vec3 vn; out vec3 vc; out vec2 vm; flat out int led;
void main(){ vp=p; vn=n; vc=c; vm=m.yz; led=int(m.x); gl_Position=u_mvp*vec4(p,1.0); }"#;

const FRAG: &str = r#"#version 330 core
in vec3 vp; in vec3 vn; in vec3 vc; in vec2 vm; flat in int led; out vec4 o;
uniform vec3 u_eye; uniform int u_glass; uniform vec4 u_at[12]; uniform vec3 u_col[12]; uniform float u_run;
void main(){
  vec3 v=normalize(u_eye-vp); vec3 n=normalize(vn); if(dot(n,v)<0.0) n=-n;
  float edge=pow(1.0-max(dot(n,v),0.0),4.0);
  vec3 key=normalize(vec3(0.5,0.9,0.75));
  if(u_glass==1 && led!=-1){
    // Aspas girando: un velo claro, con más luz junto al buje.
    vec3 l=(led>=0?u_col[led]*vm.x*1.9:vec3(0.0))+vc*(0.30+0.25*max(dot(n,key),0.0));
    l=pow(1.0-exp(-l*1.45),vec3(1.0/2.2)); float a=clamp(vm.y+max(l.r,max(l.g,l.b))*0.45,0.0,0.96);
    o=vec4(l*a,a); return;
  }
  if(u_glass==1){
    vec3 h=normalize(key+v); float s=pow(max(dot(n,h),0.0),90.0)*0.20;
    float sheen=smoothstep(0.0,0.5,fract((vp.x+vp.y*0.7+vp.z*0.5)/620.0))*0.014;
    vec3 c=vec3(0.75,0.85,1.0)*(0.012+sheen+edge*0.30+s);
    o=vec4(c,0.10+edge*0.25); return;
  }
  if(vm.y>1.5){
    // Espejo infinito de la bomba: se sigue la mirada hacia dentro del pozo hasta tocar la pared,
    // y cada tramo repite el anillo de luz un poco más apagado, hasta perderse en azul.
    const float R=19.0, H=10.0; vec2 q=vp.xy-vec2(141.5,324.0); vec3 d=-v; vec2 s=d.xy/max(-d.z,0.08);
    float a=dot(s,s)+1e-5, b=dot(q,s), t=(-b+sqrt(max(b*b+a*(R*R-dot(q,q)),0.0)))/a;
    float n0=t/H, band=0.62+0.38*smoothstep(0.42,0.0,abs(fract(n0)-0.2)), w=max(u_col[led].r,max(u_col[led].g,u_col[led].b));
    vec3 c=u_col[led]*band*exp(-n0*0.75)*0.62+vec3(0.012,0.10,0.27)*w*exp(-n0*0.16)*(0.4+0.6*band)*0.75;
    c+=vec3(0.7,0.8,1.0)*(edge*0.10+pow(max(dot(n,normalize(key+v)),0.0),60.0)*0.05);
    o=vec4(pow(1.0-exp(-c*1.45),vec3(1.0/2.2)),1.0); return;
  }
  vec3 l=vc*(0.16+0.12*n.y+0.42*max(dot(n,key),0.0)+0.20*max(dot(n,normalize(vec3(-0.6,0.3,0.7))),0.0));
  l+=vc*0.55*max(dot(n,normalize(vec3(-0.35,0.45,-0.82))),0.0);
  l+=vec3(0.55,0.62,0.75)*edge*0.05*(0.3+vm.y);
  l+=pow(max(dot(n,normalize(key+v)),0.0),30.0)*vm.y*0.14;
  // Reflejo de la habitación: una ventana alta y la claridad del techo.
  vec3 rf=reflect(-v,n);
  l+=vec3(0.80,0.90,1.0)*vm.y*(smoothstep(0.55,0.95,dot(rf,normalize(vec3(0.55,0.62,0.55))))*0.050+smoothstep(0.0,1.0,rf.y)*0.016);
  for(int i=0;i<12;i++){
    vec3 d=u_at[i].xyz-vp; float q=dot(d,d); d/=sqrt(q)+1e-3;
    float a=u_at[i].w/(1.0+q/5200.0);
    float df=max(dot(n,d)*0.85+0.15,0.0);
    float sp=pow(max(dot(n,normalize(d+v)),0.0),26.0)*vm.y;
    l+=u_col[i]*a*(vc*df*2.0+0.0015*df+sp*0.30);
  }
  if(led>=0){ vec3 e=u_col[led]; float k=vm.x;
    // La luz que cruza la barra del soporte: cabeza viva y una estela detrás.
    if(led==10 && u_run>=0.0){ float d=u_run*1.3-(vp.x-50.0)/244.0; k*=smoothstep(-0.02,0.02,d)*smoothstep(0.34,0.06,d); }
    float w=max(e.r,max(e.g,e.b)); l+=e*k*1.25+vec3(w)*k*k*0.035; }
  l=1.0-exp(-l*1.45);
  o=vec4(pow(l,vec3(1.0/2.2)),1.0);
}"#;

const HALO_V: &str = r#"#version 330 core
uniform mat4 u_mvp; uniform vec3 u_c; uniform vec3 u_r; uniform vec3 u_u; uniform float u_s; out vec2 q;
void main(){ q=vec2((gl_VertexID&1)*2-1,(gl_VertexID>>1)*2-1); gl_Position=u_mvp*vec4(u_c+(u_r*q.x+u_u*q.y)*u_s,1.0); }"#;
const HALO_F: &str = r#"#version 330 core
in vec2 q; out vec4 o; uniform vec3 u_col;
void main(){ float d=max(1.0-dot(q,q),0.0); o=vec4(pow(max(u_col,0.0),vec3(0.7))*d*d*d*0.26*smoothstep(0.12,0.42,length(q)),0.0); }"#;

const COPY_V: &str = r#"#version 330 core
out vec2 uv; void main(){ uv=vec2(gl_VertexID&1,gl_VertexID>>1); gl_Position=vec4(uv*2.0-1.0,0.0,1.0); }"#;
const COPY_F: &str = r#"#version 330 core
in vec2 uv; out vec4 o; uniform sampler2D t;
// Un foco suave detrás de la torre, para que su silueta negra se despegue del fondo.
void main(){ o=texture(t,uv); vec2 d=(uv-vec2(0.5,0.52))*vec2(2.1,1.95);
  float b=pow(max(1.0-dot(d,d),0.0),1.6)*0.17, g=fract(sin(dot(gl_FragCoord.xy,vec2(12.9898,78.233)))*43758.5453)/255.0;
  o.rgb+=(1.0-o.a)*max(vec3(0.62,0.68,0.82)*b+(b>0.0?g-0.002:0.0),0.0); }"#;

struct Gl {
    main: glow::Program,
    halo: glow::Program,
    copy: glow::Program,
    solid: (glow::VertexArray, i32),
    panel: (glow::VertexArray, i32),
    glass: (glow::VertexArray, i32),
    empty: glow::VertexArray,
    /// Lienzo suavizado, lienzo final, su textura y su tamaño.
    target: Option<(glow::Framebuffer, [glow::Renderbuffer; 2], glow::Framebuffer, glow::Texture, [i32; 2])>,
}

fn program(gl: &glow::Context, v: &str, f: &str) -> Result<glow::Program, String> {
    unsafe {
        let p = gl.create_program()?;
        for (kind, src) in [(glow::VERTEX_SHADER, v), (glow::FRAGMENT_SHADER, f)] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, src);
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
            gl.attach_shader(p, s);
            gl.delete_shader(s);
        }
        gl.link_program(p);
        if gl.get_program_link_status(p) { Ok(p) } else { Err(gl.get_program_info_log(p)) }
    }
}

fn upload(gl: &glow::Context, m: &Mesh) -> Result<(glow::VertexArray, i32), String> {
    unsafe {
        let (vao, vbo) = (gl.create_vertex_array()?, gl.create_buffer()?);
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        let bytes = std::slice::from_raw_parts(m.v.as_ptr().cast::<u8>(), std::mem::size_of_val(&m.v[..]));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STATIC_DRAW);
        for i in 0..4 {
            gl.enable_vertex_attrib_array(i);
            gl.vertex_attrib_pointer_f32(i, 3, glow::FLOAT, false, FLOATS as i32 * 4, i as i32 * 12);
        }
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        Ok((vao, (m.v.len() / FLOATS) as i32))
    }
}

impl Gl {
    fn new(gl: &glow::Context) -> Result<Gl, String> {
        let [solid, panel, glass] = build();
        Ok(Gl {
            main: program(gl, VERT, FRAG)?,
            halo: program(gl, HALO_V, HALO_F)?,
            copy: program(gl, COPY_V, COPY_F)?,
            solid: upload(gl, &solid)?,
            panel: upload(gl, &panel)?,
            glass: upload(gl, &glass)?,
            empty: unsafe { gl.create_vertex_array()? },
            target: None,
        })
    }

    /// Lienzo aparte del tamaño del hueco: así tiene profundidad y bordes suaves sin tocar el resto.
    fn canvas(&mut self, gl: &glow::Context, size: [i32; 2]) -> Result<(glow::Framebuffer, glow::Framebuffer, glow::Texture), String> {
        if let Some((a, _, b, t, s)) = &self.target {
            if *s == size {
                return Ok((*a, *b, *t));
            }
        }
        unsafe {
            if let Some((a, rb, b, t, _)) = self.target.take() {
                gl.delete_framebuffer(a);
                gl.delete_framebuffer(b);
                rb.into_iter().for_each(|r| gl.delete_renderbuffer(r));
                gl.delete_texture(t);
            }
            let ms = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ms));
            let rb = [gl.create_renderbuffer()?, gl.create_renderbuffer()?];
            for (r, (fmt, slot)) in rb.iter().zip([(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)]) {
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(*r));
                gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, 4, fmt, size[0], size[1]);
                gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, slot, glow::RENDERBUFFER, Some(*r));
            }
            let ok = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            let out = gl.create_framebuffer()?;
            let tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size[0], size[1], 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            for k in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, glow::LINEAR as i32);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(out));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
            if !ok {
                return Err("la gráfica no admite el lienzo 3D".into());
            }
            self.target = Some((ms, rb, out, tex, size));
            Ok((ms, out, tex))
        }
    }

    fn draw(&mut self, gl: &glow::Context, cam: Camera, open: bool, lights: [V3; LEDS], run: Option<f32>, view: [i32; 4], clip: [i32; 4], screen: Option<glow::Framebuffer>) -> Result<(), String> {
        let size = [view[2].max(1), view[3].max(1)];
        let made = self.canvas(gl, size);
        unsafe {
            if let Ok((ms, out, tex)) = made {
                let mvp = cam.matrix(size[0] as f32 / size[1] as f32);
                let (eye, right, up, _) = cam.frame();
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ms));
                gl.viewport(0, 0, size[0], size[1]);
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::CULL_FACE);
                gl.disable(glow::FRAMEBUFFER_SRGB);
                gl.enable(glow::DEPTH_TEST);
                gl.depth_func(glow::LESS);
                gl.depth_mask(true);
                gl.color_mask(true, true, true, true);
                gl.disable(glow::BLEND);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear_depth_f32(1.0);
                gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
                let at = |p, n: &str| gl.get_uniform_location(p, n);
                gl.use_program(Some(self.main));
                gl.uniform_matrix_4_f32_slice(at(self.main, "u_mvp").as_ref(), false, &mvp);
                gl.uniform_3_f32_slice(at(self.main, "u_eye").as_ref(), &eye);
                let spots: Vec<f32> = Led::ALL.iter().flat_map(|l| { let (p, k) = l.now(run); [p[0], p[1], p[2], k] }).collect();
                gl.uniform_4_f32_slice(at(self.main, "u_at[0]").as_ref(), &spots);
                gl.uniform_3_f32_slice(at(self.main, "u_col[0]").as_ref(), lights.as_flattened());
                gl.uniform_1_f32(at(self.main, "u_run").as_ref(), run.unwrap_or(-1.0));
                gl.uniform_1_i32(at(self.main, "u_glass").as_ref(), 0);
                gl.bind_vertex_array(Some(self.solid.0));
                gl.draw_arrays(glow::TRIANGLES, 0, self.solid.1);
                if !open {
                    gl.bind_vertex_array(Some(self.panel.0));
                    gl.draw_arrays(glow::TRIANGLES, 0, self.panel.1);
                }
                // Lo transparente, encima y sin tapar.
                gl.depth_mask(false);
                gl.enable(glow::BLEND);
                gl.blend_equation(glow::FUNC_ADD);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
                gl.use_program(Some(self.halo));
                gl.uniform_matrix_4_f32_slice(at(self.halo, "u_mvp").as_ref(), false, &mvp);
                gl.uniform_3_f32_slice(at(self.halo, "u_r").as_ref(), &right);
                gl.uniform_3_f32_slice(at(self.halo, "u_u").as_ref(), &up);
                gl.bind_vertex_array(Some(self.empty));
                for (l, c) in Led::ALL.iter().zip(&lights) {
                    let (s, p) = (l.at().1, l.now(run).0);
                    let p = add(p, mul(unit(sub(eye, p)), 14.0));
                    gl.uniform_3_f32_slice(at(self.halo, "u_c").as_ref(), &p);
                    gl.uniform_1_f32(at(self.halo, "u_s").as_ref(), s);
                    gl.uniform_3_f32_slice(at(self.halo, "u_col").as_ref(), c);
                    gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
                }
                gl.use_program(Some(self.main));
                gl.uniform_1_i32(at(self.main, "u_glass").as_ref(), 1);
                gl.bind_vertex_array(Some(self.glass.0));
                let from = if open { VEIL as i32 } else { 0 };
                gl.draw_arrays(glow::TRIANGLES, from, self.glass.1 - from);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(ms));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(out));
                gl.blit_framebuffer(0, 0, size[0], size[1], 0, 0, size[0], size[1], glow::COLOR_BUFFER_BIT, glow::NEAREST);
                // Y al sitio que le toca en la ventana.
                gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
                gl.disable(glow::DEPTH_TEST);
                gl.enable(glow::SCISSOR_TEST);
                gl.scissor(clip[0], clip[1], clip[2], clip[3]);
                gl.viewport(view[0], view[1], view[2], view[3]);
                gl.use_program(Some(self.copy));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.uniform_1_i32(at(self.copy, "t").as_ref(), 0);
                gl.bind_vertex_array(Some(self.empty));
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            // Todo como estaba, para que el resto de la ventana se pinte igual.
            gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
            gl.bind_vertex_array(None);
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(true);
        }
        made.map(|_| ())
    }
}

/// La vista 3D: su cámara y lo que guarda la gráfica.
#[derive(Default)]
pub struct View {
    pub cam: Camera,
    /// Sin la tapa de chapa, para ver la fuente, el disco y los cables.
    pub open: bool,
    gl: Arc<Mutex<Option<Result<Gl, String>>>>,
}

impl View {
    /// Dibuja la torre en `r`; `run` es por dónde va la luz que cruza la barra del soporte; `color` da la luz de cada punto (0 a 1, tal cual se ve en pantalla).
    pub fn paint(&self, p: &egui::Painter, r: Rect, run: Option<f32>, color: impl Fn(Led) -> V3) {
        let lights = Led::ALL.map(|l| color(l).map(|v| v.max(0.0).powf(2.2)));
        let (cam, open, store) = (self.cam, self.open, self.gl.clone());
        let f = eframe::egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            let mut s = store.lock().unwrap();
            let (v, c) = (info.viewport_in_pixels(), info.clip_rect_in_pixels());
            let failed = match s.get_or_insert_with(|| Gl::new(gl)) {
                Ok(g) => g.draw(gl, cam, open, lights, run, [v.left_px, v.from_bottom_px, v.width_px, v.height_px], [c.left_px, c.from_bottom_px, c.width_px, c.height_px], painter.intermediate_fbo()).err(),
                Err(_) => None,
            };
            if let Some(e) = failed {
                *s = Some(Err(e));
            }
        });
        p.add(egui::PaintCallback { rect: r, callback: Arc::new(f) });
    }

    /// Por qué no se puede dibujar, si ha fallado.
    pub fn error(&self) -> Option<String> {
        self.gl.lock().unwrap().as_ref().and_then(|g| g.as_ref().err().cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    fn project(cam: &Camera, r: Rect, p: V3) -> Pos2 {
        let m = cam.matrix(r.width() / r.height());
        let v = |i: usize| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i];
        pos2(r.center().x + v(0) / v(3) * r.width() / 2.0, r.center().y - v(1) / v(3) * r.height() / 2.0)
    }

    #[test]
    fn everything_stays_inside_the_case() {
        let parts = build();
        assert!(parts.iter().all(|m| m.v.len() % (FLOATS * 3) == 0));
        for v in parts.iter().flat_map(|m| m.v.chunks(FLOATS)) {
            assert!(v.iter().all(|x| x.is_finite()));
            assert!((-3.0..=528.0).contains(&v[0]) && (-0.1..=550.1).contains(&v[1]) && (-1.1..=324.0).contains(&v[2]), "{:?}", &v[..3]);
            assert!((-2.0..LEDS as f32).contains(&v[9]));
        }
    }

    #[test]
    fn the_whole_case_fits_on_screen_from_the_start() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(700.0, 420.0));
        for x in [0.0, 525.0] {
            for y in [0.0, 550.0] {
                for z in [0.0, 315.0] {
                    let q = project(&Camera::default(), r, [x, y, z]);
                    assert!(r.contains(q), "{q:?}");
                }
            }
        }
    }

    #[test]
    fn pointing_at_a_piece_finds_it() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(700.0, 420.0));
        let cam = Camera::default();
        for l in [Led::Pump, Led::GpuLogo, Led::Top2] {
            assert_eq!(cam.pick(r, project(&cam, r, l.at().0)).map(Led::part), Some(l.part()), "{l:?}");
        }
        assert_eq!(cam.pick(r, pos2(12.0, 22.0)), None);
    }
}
