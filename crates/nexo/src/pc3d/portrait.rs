//! Retratos de las piezas sueltas para la vista de aparatos, sacados de la misma réplica 3D.
//! Cada uno son dos imágenes: la pieza apagada y, aparte, su luz en blanco, que la ventana tiñe
//! con el color que tenga puesto. Se vuelven a hacer con
//! `NEXO_RETRATOS=carpeta cargo test -p nexo --bin nexo portraits -- --ignored`.

use super::*;

const W: usize = 640;
const H: usize = 480;
/// Muestras por punto en cada dirección, para que los bordes salgan suaves.
const SS: usize = 3;

struct Shot {
    name: &'static str,
    solid: Mesh,
    haze: Mesh,
    /// Desde dónde se mira (giro y altura) y a qué se apunta.
    yaw: f32,
    pitch: f32,
    roll: f32,
}

/// Gira la malla para que la pieza mire a la cámara.
fn turned(m: Mesh, f: impl Fn(V3) -> V3) -> Mesh {
    let mut v = m.v;
    for q in v.chunks_mut(FLOATS) {
        let (p, n) = (f([q[0], q[1], q[2]]), f([q[3], q[4], q[5]]));
        q[..3].copy_from_slice(&p);
        q[3..6].copy_from_slice(&n);
    }
    Mesh { v }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn tone(l: V3) -> V3 {
    l.map(|x| (1.0 - (-x.max(0.0) * 1.45).exp()).powf(1.0 / 2.2))
}

/// Lo mismo que hace el sombreador de la torre, con la luz a `w` (0 apagada, 1 blanca).
fn shade(p: V3, n: V3, q: &[f32], eye: V3, haze: bool, w: f32) -> [f32; 4] {
    let (c, led, k, gloss) = ([q[0], q[1], q[2]], q[3], q[4], q[5]);
    let v = unit(sub(eye, p));
    let mut n = unit(n);
    if dot(n, v) < 0.0 {
        n = mul(n, -1.0);
    }
    let edge = (1.0 - dot(n, v).max(0.0)).powi(4);
    let key = unit([0.5, 0.9, 0.75]);
    let glow = if led >= 0.0 { w } else { 0.0 };
    if haze {
        let l = tone(c.map(|c| glow * k * 1.9 + c * (0.30 + 0.25 * dot(n, key).max(0.0))));
        let a = (gloss + l[0].max(l[1]).max(l[2]) * 0.45).clamp(0.0, 0.96);
        return [l[0] * a, l[1] * a, l[2] * a, a];
    }
    if gloss > 1.5 {
        let (r, h) = (PUMP_HOLE, 10.0);
        let (qx, qy) = (p[0] - 141.5, p[1] - 324.0);
        let z = v[2].max(0.08);
        let (sx, sy) = (-v[0] / z, -v[1] / z);
        let a = sx * sx + sy * sy + 1e-5;
        let b = qx * sx + qy * sy;
        let t = (-b + (b * b + a * (r * r - qx * qx - qy * qy)).max(0.0).sqrt()) / a;
        let m = t / h;
        let band = 0.62 + 0.38 * (1.0 - smooth(0.0, 0.42, (m.fract() - 0.2).abs()));
        let deep = w * (-m * 0.16).exp() * (0.4 + 0.6 * band) * 0.75;
        let near = w * band * (-m * 0.75).exp() * 0.62;
        let c = tone([near + 0.012 * deep, near + 0.10 * deep, near + 0.27 * deep]);
        return [c[0], c[1], c[2], 1.0];
    }
    let d = |x: V3| dot(n, unit(x)).max(0.0);
    let base = 0.16 + 0.12 * n[1] + 0.42 * dot(n, key).max(0.0) + 0.20 * d([-0.6, 0.3, 0.7]) + 0.35 * d([0.1, 0.1, 1.0]);
    let rf = sub(mul(n, 2.0 * dot(n, v)), v);
    let shine = d(add(key, v)).powi(30) * gloss * 0.14 + gloss * (smooth(0.55, 0.95, dot(rf, unit([0.55, 0.62, 0.55]))) * 0.050 + smooth(0.0, 1.0, rf[1]) * 0.016);
    let rim = edge * 0.05 * (0.3 + gloss) * 0.62;
    let l = c.map(|c| c * base + shine + rim + glow * (k * 1.25 + k * k * 0.035));
    let c = tone(l);
    [c[0], c[1], c[2], 1.0]
}

/// Dibuja la pieza encajada en el cuadro, con fondo transparente.
fn render(s: &Shot, w: f32) -> Vec<[f32; 4]> {
    let (iw, ih) = (W * SS, H * SS);
    let (sy, cy) = s.yaw.sin_cos();
    let (sp, cp) = s.pitch.sin_cos();
    let out = [sy * cp, sp, cy * cp];
    let right0 = unit(cross(Y, out));
    let up0 = cross(out, right0);
    let (sr, cr) = s.roll.sin_cos();
    let right = add(mul(right0, cr), mul(up0, sr));
    let up = sub(mul(up0, cr), mul(right0, sr));
    let all = || s.solid.v.chunks(FLOATS).chain(s.haze.v.chunks(FLOATS)).map(|q| [q[0], q[1], q[2]]);
    let (lo, hi) = all().fold(([f32::MAX; 3], [f32::MIN; 3]), |a, p| (std::array::from_fn(|i| a.0[i].min(p[i])), std::array::from_fn(|i| a.1[i].max(p[i]))));
    let c = mul(add(lo, hi), 0.5);
    let size = dot(sub(hi, lo), sub(hi, lo)).sqrt();
    let eye = add(c, mul(out, size * 3.2));
    let flat = |p: V3| {
        let d = sub(p, eye);
        let z = -dot(d, out);
        [dot(d, right) / z, dot(d, up) / z, z]
    };
    let (a, b) = all().map(flat).fold(([f32::MAX; 2], [f32::MIN; 2]), |a, p| ([a.0[0].min(p[0]), a.0[1].min(p[1])], [a.1[0].max(p[0]), a.1[1].max(p[1])]));
    let k = ((iw as f32 - 12.0) / (b[0] - a[0])).min((ih as f32 - 12.0) / (b[1] - a[1]));
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let mut px = vec![[0.0f32; 4]; iw * ih];
    let mut depth = vec![f32::MAX; iw * ih];
    for (mesh, haze) in [(&s.solid, false), (&s.haze, true)] {
        for t in mesh.v.chunks(FLOATS * 3) {
            let v = [&t[..FLOATS], &t[FLOATS..2 * FLOATS], &t[2 * FLOATS..]];
            let q = v.map(|v| {
                let f = flat([v[0], v[1], v[2]]);
                [(f[0] - mid[0]) * k + iw as f32 / 2.0, ih as f32 / 2.0 - (f[1] - mid[1]) * k, f[2]]
            });
            let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let span = |i: usize, max: usize| {
                let (l, h) = q.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[i]), a.1.max(p[i])));
                (l.floor().max(0.0) as usize, (h.ceil().max(0.0) as usize).min(max))
            };
            let ((x0, x1), (y0, y1)) = (span(0, iw), span(1, ih));
            for y in y0..y1 {
                for x in x0..x1 {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let e = |a: [f32; 3], b: [f32; 3]| ((b[0] - a[0]) * (fy - a[1]) - (b[1] - a[1]) * (fx - a[0])) / area;
                    let l = [e(q[1], q[2]), e(q[2], q[0]), e(q[0], q[1])];
                    if l.iter().any(|v| *v < 0.0) {
                        continue;
                    }
                    let iz = l[0] / q[0][2] + l[1] / q[1][2] + l[2] / q[2][2];
                    let z = 1.0 / iz;
                    let i = y * iw + x;
                    if z >= depth[i] {
                        continue;
                    }
                    let at: [f32; FLOATS] = std::array::from_fn(|j| (0..3).map(|m| v[m][j] * l[m] / q[m][2]).sum::<f32>() * z);
                    let c = shade([at[0], at[1], at[2]], [at[3], at[4], at[5]], &at[6..], eye, haze, w);
                    if haze {
                        for j in 0..4 {
                            px[i][j] = c[j] + px[i][j] * (1.0 - c[3]);
                        }
                    } else {
                        depth[i] = z;
                        px[i] = c;
                    }
                }
            }
        }
    }
    let n = (SS * SS) as f32;
    (0..W * H).map(|i| std::array::from_fn(|j| (0..SS * SS).map(|s| px[(i / W * SS + s / SS) * iw + i % W * SS + s % SS][j]).sum::<f32>() / n)).collect()
}

fn shots() -> Vec<Shot> {
    let mut out = vec![];
    // Los dos de delante, uno algo detrás del otro.
    let (mut m, mut g) = (Mesh::default(), Mesh::default());
    let ink = paint([0.40, 0.41, 0.43], 0.2);
    for (x, z) in [(-120.0, 0.0), (0.0, 118.0)] {
        m.fan([x, 0.0, -z], X, 200.0, Kind::Front, Some(Led::FrontTop), 0.34, &mut g);
        m.tt([x + 10.0, -3.0, -z + 12.5], BACK, Y, 17.0, ink);
        m.label("thermaltake", [x + 9.9, -14.0, -z + 16.0], BACK, Y, 5.4, Face::Bold, 32.0, 0.0, ink);
    }
    let front = |p: V3| [-p[2], p[1], p[0]];
    out.push(Shot { name: "delanteros", solid: turned(m, front), haze: turned(g, front), yaw: -0.38, pitch: 0.30, roll: 0.0 });
    // El radiador con sus tres ventiladores, visto por debajo.
    let (mut m, mut g) = (Mesh::default(), Mesh::default());
    radiator(&mut m, &mut g);
    let down = |p: V3| [p[0], p[2], -p[1]];
    out.push(Shot { name: "radiador", solid: turned(m, down), haze: turned(g, down), yaw: -0.45, pitch: 0.42, roll: 0.10 });
    // La bomba, con el arranque de sus dos tubos.
    let mut m = Mesh::default();
    pump(&mut m);
    for dy in [0.0, -15.0] {
        m.tube(&[[182.0, 322.0 + dy, 132.0], [197.0, 314.0 + dy, 134.0 - dy], [212.0, 296.0 + dy, 134.0 - dy], [220.0, 276.0 + dy, 130.0 - dy]], 7.4, paint([0.030, 0.031, 0.036], 0.25));
    }
    out.push(Shot { name: "bomba", solid: m, haze: Mesh::default(), yaw: 0.50, pitch: 0.42, roll: 0.0 });
    // Y el soporte de la gráfica.
    let mut m = Mesh::default();
    holder(&mut m);
    // A este tamaño la línea de luz real no llega a un punto: aquí va más ancha.
    m.cube([50.0, 169.5, 236.0], [294.0, 178.5, 238.2], lit(Led::Holder, 1.7));
    out.push(Shot { name: "soporte", solid: m, haze: Mesh::default(), yaw: -1.0, pitch: 0.34, roll: 0.24 });
    out
}

#[test]
#[ignore = "escribe las imágenes de fotos/"]
fn portraits() {
    let Ok(dir) = std::env::var("NEXO_RETRATOS") else { return };
    std::thread::scope(|t| {
        for s in shots() {
            let dir = &dir;
            t.spawn(move || {
                let (off, on) = (render(&s, 0.0), render(&s, 1.0));
                let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                let save = |what: &str, f: &dyn Fn(usize) -> [u8; 4]| {
                    let img = image::RgbaImage::from_fn(W as u32, H as u32, |x, y| image::Rgba(f(y as usize * W + x as usize)));
                    img.save(format!("{dir}/{}{what}.png", s.name)).unwrap();
                };
                // Apagada, con transparencia normal; la luz es lo que se suma encima.
                save("", &|i| {
                    let p = off[i];
                    let a = p[3].max(1e-4);
                    [byte(p[0] / a), byte(p[1] / a), byte(p[2] / a), byte(p[3])]
                });
                save("-luz", &|i| [0, 1, 2, 3].map(|j| if j == 3 { 255 } else { byte(on[i][j] - off[i][j]) }));
            });
        }
    });
}
