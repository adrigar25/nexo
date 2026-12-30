//! Dibujos de los aparatos de este PC, con sus luces encendidas del color real.
//! Cada dibujo usa sus propias coordenadas (como un SVG) y `Xf` lo coloca en pantalla.

use crate::theme::white;
use crate::tower::{Pic, Slot};
use eframe::egui::{epaint::RectShape, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureId, Vec2};
use std::f32::consts::TAU;

/// Parte del equipo que se puede tocar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Gpu,
    Board,
    Aio,
    Kb,
    Ds4,
    Mouse,
    Head,
    Ram,
    /// Tira de luz del borde de la mesa.
    Strip,
}

impl Part {
    pub const ALL: [Part; 9] = [Part::Gpu, Part::Board, Part::Ram, Part::Aio, Part::Kb, Part::Ds4, Part::Mouse, Part::Head, Part::Strip];
    /// Las que tienen luces, en el orden de la rejilla de Iluminación.
    pub const LIT: [Part; 7] = [Part::Gpu, Part::Board, Part::Ram, Part::Aio, Part::Kb, Part::Ds4, Part::Strip];

    /// El aparato de Nexo que controla sus luces (o sus ajustes si no tiene luces).
    pub fn device_id(self) -> &'static str {
        match self {
            Part::Gpu => "gpu-gigabyte-rgb",
            Part::Board => "msi-mystic-7c56",
            Part::Aio => "lianli-galahad2",
            Part::Kb => "ozone-keyboard",
            Part::Ds4 => "ds4",
            Part::Mouse => "logi-mouse",
            Part::Head => "logi-headset",
            Part::Ram => "ram",
            Part::Strip => "govee-strip",
        }
    }
}

/// Luz de una pieza para dibujar: `None` = apagada. `a` (0..1) es brillo y efecto.
#[derive(Clone, Copy)]
pub struct Lit {
    pub color: Option<Color32>,
    pub a: f32,
}

impl Lit {
    pub const OFF: Lit = Lit { color: None, a: 0.0 };
}

const BODY: Color32 = Color32::from_rgb(0x17, 0x17, 0x1D);
const DARK: Color32 = Color32::from_rgb(0x0E, 0x0E, 0x12);
const MID: Color32 = Color32::from_rgb(0x20, 0x20, 0x28);
const UNLIT: Color32 = Color32::from_rgb(0x2A, 0x2A, 0x31);

/// Transformación de coordenadas del dibujo a pantalla.
#[derive(Clone, Copy)]
pub struct Xf {
    pub o: Pos2,
    pub s: f32,
}

impl Xf {
    pub fn p(&self, x: f32, y: f32) -> Pos2 {
        self.o + vec2(x, y) * self.s
    }
    pub fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), vec2(w, h) * self.s)
    }
    pub fn l(&self, v: f32) -> f32 {
        v * self.s
    }
    #[allow(dead_code)]
    /// Sub-dibujo de `w`×`h` en (x, y) que ocupa `bw`×`bh`, centrado.
    pub fn sub(&self, x: f32, y: f32, bw: f32, bh: f32, w: f32, h: f32) -> Xf {
        Xf::fit(self.r(x, y, bw, bh), w, h)
    }
    /// Encaja un dibujo de `w`×`h` en `outer`, centrado y sin deformar.
    pub fn fit(outer: Rect, w: f32, h: f32) -> Xf {
        let s = (outer.width() / w).min(outer.height() / h);
        Xf { o: outer.center() - vec2(w, h) * s / 2.0, s }
    }
}

fn body(p: &Painter, r: Rect, rad: f32, fill: Color32, o: f32) {
    p.rect_filled(r, rad, fill);
    p.rect_stroke(r, rad, Stroke::new(1.0, white(o)), StrokeKind::Inside);
}

/// Cuánto del color se ve en la propia tira: nada al apagarse y, en cuanto se enciende, lo bastante para reconocerlo.
fn tint(a: f32) -> f32 {
    0.25 * (a / 0.2).min(1.0) + 0.75 * a
}

/// Tira de luz con resplandor.
fn glow_rect(p: &Painter, r: Rect, rad: f32, lit: Lit) {
    let Some(c) = lit.color else {
        p.rect_filled(r, rad, UNLIT);
        return;
    };
    let a = lit.a;
    p.add(RectShape::filled(r.expand(6.0), rad + 6.0, c.gamma_multiply(0.30 * a)).with_blur_width(18.0));
    p.add(RectShape::filled(r.expand(2.0), rad + 2.0, c.gamma_multiply(0.55 * a)).with_blur_width(6.0));
    p.rect_filled(r, rad, UNLIT.lerp_to_gamma(c, tint(a)));
}

/// Anillo de luz con resplandor.
fn glow_ring(p: &Painter, c: Pos2, r: f32, w: f32, lit: Lit) {
    let Some(col) = lit.color else {
        p.circle_stroke(c, r, Stroke::new(w, UNLIT));
        return;
    };
    let a = lit.a;
    p.circle_stroke(c, r, Stroke::new(w + 12.0, col.gamma_multiply(0.08 * a)));
    p.circle_stroke(c, r, Stroke::new(w + 6.0, col.gamma_multiply(0.18 * a)));
    p.circle_stroke(c, r, Stroke::new(w + 2.0, col.gamma_multiply(0.35 * a)));
    p.circle_stroke(c, r, Stroke::new(w, UNLIT.lerp_to_gamma(col, tint(a))));
}

/// Aspas de ventilador: segmentos curvos entre `r0` y `r1`.
fn blades(p: &Painter, c: Pos2, r0: f32, r1: f32, n: usize, w: f32, col: Color32) {
    for k in 0..n {
        let a = k as f32 / n as f32 * TAU;
        let pts: Vec<Pos2> = (0..=6)
            .map(|i| {
                let t = i as f32 / 6.0;
                let rr = r0 + (r1 - r0) * t;
                c + Vec2::angled(a + t * 0.7) * rr
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(w, col)));
    }
}

/// Gráfica Gigabyte RTX 4070 GAMING OC: tres ventiladores y tira de luz arriba. 270×84.
pub fn gpu(p: &Painter, x: Xf, lit: Lit, o: f32) {
    body(p, x.r(1.0, 10.0, 268.0, 72.0), x.l(9.0), BODY, o);
    p.rect_filled(x.r(2.0, 11.0, 266.0, 11.0), x.l(6.0), Color32::from_rgb(0x1D, 0x1D, 0x24));
    glow_rect(p, x.r(14.0, 2.0, 200.0, 5.0), x.l(2.5), lit);
    glow_rect(p, x.r(226.0, 2.0, 30.0, 5.0), x.l(2.5), lit);
    for cx in [52.0, 135.0, 218.0] {
        let c = x.p(cx, 50.0);
        p.circle_filled(c, x.l(27.0), DARK);
        p.circle_stroke(c, x.l(27.0), Stroke::new(1.0, white(0.12)));
        blades(p, c, x.l(9.0), x.l(24.0), 9, x.l(4.0), white(0.08));
        p.circle_filled(c, x.l(7.0), Color32::from_rgb(0x24, 0x24, 0x2C));
    }
}

/// Placa MSI B550 Gaming Plus con memoria y tira de luz. 180×170.
pub fn board(p: &Painter, x: Xf, lit: Lit, o: f32) {
    body(p, x.r(1.0, 1.0, 178.0, 168.0), x.l(6.0), Color32::from_rgb(0x11, 0x11, 0x16), o);
    p.rect_filled(x.r(8.0, 8.0, 30.0, 70.0), x.l(4.0), Color32::from_rgb(0x1C, 0x1C, 0x23));
    body(p, x.r(56.0, 22.0, 46.0, 46.0), x.l(4.0), Color32::from_rgb(0x1A, 0x1A, 0x21), 0.10);
    for (i, rx) in [118.0, 128.0, 138.0, 148.0].into_iter().enumerate() {
        p.rect_filled(x.r(rx, 12.0, 6.0, 66.0), x.l(2.0), MID);
        if i % 2 == 1 {
            p.rect_filled(x.r(rx, 12.0, 6.0, 6.0), x.l(2.0), white(0.22));
        }
    }
    p.rect_filled(x.r(10.0, 100.0, 160.0, 6.0), x.l(2.0), Color32::from_rgb(0x24, 0x24, 0x2C));
    p.rect_filled(x.r(10.0, 138.0, 110.0, 5.0), x.l(2.0), MID);
    body(p, x.r(122.0, 118.0, 44.0, 34.0), x.l(5.0), Color32::from_rgb(0x1B, 0x1B, 0x22), 0.08);
    glow_rect(p, x.r(172.0, 104.0, 3.0, 56.0), x.l(1.5), lit);
    glow_rect(p, x.r(128.0, 154.0, 32.0, 3.0), x.l(1.5), lit);
}

/// Radiador de la Lian Li Galahad II Trinity con tres ventiladores de anillo. 270×64.
pub fn radiator(p: &Painter, x: Xf, lit: Lit, o: f32) {
    body(p, x.r(1.0, 1.0, 268.0, 62.0), x.l(8.0), Color32::from_rgb(0x14, 0x14, 0x19), o);
    for cx in [47.0, 135.0, 223.0] {
        let c = x.p(cx, 32.0);
        p.circle_filled(c, x.l(25.0), Color32::from_rgb(0x0D, 0x0D, 0x11));
        blades(p, c, x.l(6.0), x.l(20.0), 9, x.l(4.0), white(0.07));
        glow_ring(p, c, x.l(24.0), x.l(2.5), lit);
    }
}

/// Bomba de la Galahad: dos anillos. 60×60.
#[allow(dead_code)]
pub fn pump(p: &Painter, x: Xf, lit: Lit, o: f32) {
    let c = x.p(30.0, 30.0);
    p.circle_filled(c, x.l(27.0), Color32::from_rgb(0x15, 0x15, 0x1B));
    p.circle_stroke(c, x.l(27.0), Stroke::new(1.0, white(o)));
    glow_ring(p, c, x.l(20.0), x.l(3.0), lit);
    glow_ring(p, c, x.l(12.0), x.l(1.5), Lit { a: lit.a * 0.6, ..lit });
}

/// Teclado Ozone Battle Royale con teclas retroiluminadas y luz por debajo. 280×92.
pub fn keyboard(p: &Painter, x: Xf, lit: Lit, o: f32) {
    if let Some(c) = lit.color {
        p.add(RectShape::filled(x.r(14.0, 78.0, 252.0, 10.0), x.l(5.0), c.gamma_multiply(0.45 * lit.a)).with_blur_width(x.l(14.0)));
    }
    body(p, x.r(1.0, 6.0, 278.0, 76.0), x.l(9.0), Color32::from_rgb(0x16, 0x16, 0x1C), o);
    if let Some(c) = lit.color {
        p.add(RectShape::filled(x.r(14.0, 14.0, 252.0, 62.0), x.l(6.0), c.gamma_multiply(0.12 * lit.a)).with_blur_width(x.l(16.0)));
    }
    let key = match lit.color {
        Some(c) => UNLIT.lerp_to_gamma(c, 0.25 + 0.35 * lit.a),
        None => Color32::from_rgb(0x22, 0x22, 0x29),
    };
    for (r, (n, w)) in [(14, 1.0), (14, 1.0), (13, 1.1), (12, 1.2), (8, 1.6)].into_iter().enumerate() {
        let kw = 17.0 * w;
        let mut kx = 10.0 + if r == 4 { 40.0 } else { r as f32 * 3.0 };
        for _ in 0..n {
            p.rect_filled(x.r(kx, 13.0 + r as f32 * 13.4, kw - 3.0, 10.0), x.l(2.0), key);
            kx += kw + 1.2;
        }
    }
}

/// Ratón Logitech. 50×84.
pub fn mouse(p: &Painter, x: Xf, o: f32) {
    body(p, x.r(3.0, 2.0, 44.0, 80.0), x.l(22.0), BODY, o);
    p.line_segment([x.p(25.0, 3.0), x.p(25.0, 28.0)], Stroke::new(1.0, white(0.10)));
    p.line_segment([x.p(5.0, 30.0), x.p(45.0, 30.0)], Stroke::new(1.0, white(0.10)));
    p.rect_filled(x.r(22.0, 10.0, 6.0, 12.0), x.l(3.0), Color32::from_rgb(0x2A, 0x2A, 0x33));
    p.circle_filled(x.p(25.0, 60.0), x.l(3.0), white(0.18));
}

/// Mando de PS4 con la barra de luz. 180×110.
pub fn ds4(p: &Painter, x: Xf, lit: Lit, o: f32) {
    let pieces = [x.r(22.0, 14.0, 136.0, 54.0), x.r(6.0, 28.0, 52.0, 80.0), x.r(122.0, 28.0, 52.0, 80.0)];
    let radii = [x.l(20.0), x.l(24.0), x.l(24.0)];
    // Contorno de la unión: primero las piezas un poco más grandes en color de borde.
    for (r, rad) in pieces.iter().zip(radii) {
        p.rect_filled(r.expand(1.0), rad + 1.0, white(o));
    }
    for (r, rad) in pieces.iter().zip(radii) {
        p.rect_filled(*r, rad, BODY);
    }
    glow_rect(p, x.r(64.0, 9.0, 52.0, 4.0), x.l(2.0), lit);
    body(p, x.r(64.0, 22.0, 52.0, 30.0), x.l(5.0), Color32::from_rgb(0x11, 0x11, 0x16), 0.10);
    for cx in [64.0, 116.0] {
        p.circle_filled(x.p(cx, 72.0), x.l(11.0), Color32::from_rgb(0x0F, 0x0F, 0x13));
        p.circle_stroke(x.p(cx, 72.0), x.l(11.0), Stroke::new(1.0, white(0.12)));
    }
    let k = white(0.18);
    p.rect_filled(x.r(34.0, 34.0, 6.0, 16.0), x.l(1.5), k);
    p.rect_filled(x.r(29.0, 39.0, 16.0, 6.0), x.l(1.5), k);
    for (cx, cy) in [(146.0, 34.0), (138.0, 42.0), (154.0, 42.0), (146.0, 50.0)] {
        p.circle_filled(x.p(cx, cy), x.l(3.5), k);
    }
}

/// Cascos Logitech PRO X 2. 110×104.
pub fn headset(p: &Painter, x: Xf, o: f32) {
    let pts: Vec<Pos2> = (0..=32)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 32.0);
            x.p(55.0 + 41.0 * a.cos(), 64.0 + 54.0 * a.sin())
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(x.l(8.0), Color32::from_rgb(0x2C, 0x2C, 0x35))));
    body(p, x.r(4.0, 54.0, 24.0, 44.0), x.l(11.0), BODY, o);
    body(p, x.r(82.0, 54.0, 24.0, 44.0), x.l(11.0), BODY, o);
}

/// Tamaño propio de cada dibujo.
pub fn size(part: Part) -> (f32, f32) {
    match part {
        Part::Gpu => (270.0, 84.0),
        Part::Board => (180.0, 170.0),
        Part::Aio => (270.0, 64.0),
        Part::Kb => (280.0, 92.0),
        Part::Ds4 => (180.0, 110.0),
        Part::Mouse => (50.0, 84.0),
        Part::Head => (110.0, 104.0),
        Part::Ram => (200.0, 70.0),
        Part::Strip => (270.0, 130.0),
    }
}

/// Dos módulos de memoria (dibujo de reserva si no hay foto).
pub fn ram(p: &Painter, x: Xf, o: f32) {
    for y in [8.0, 40.0] {
        let r = x.r(10.0, y, 180.0, 22.0);
        p.rect_filled(r, x.l(3.0), Color32::from_rgb(34, 35, 42));
        p.rect_stroke(r, x.l(3.0), Stroke::new(1.0, Color32::from_white_alpha((255.0 * o) as u8)), StrokeKind::Inside);
    }
}

/// Tablero visto un poco desde arriba, con la luz saliendo por el borde de atrás.
fn tabletop(p: &Painter, back: [Pos2; 2], front: [Pos2; 2], thick: f32, lit: Lit, o: f32) {
    let edge = Rect::from_two_pos(back[0], back[1]).expand2(vec2(-thick, thick * 0.25));
    if let Some(c) = lit.color {
        // Baño de luz en la pared de detrás.
        let k = (back[1].x - back[0].x) * 0.035 + thick;
        let wash = Rect::from_min_max(edge.min - vec2(0.0, k * 1.6), edge.max);
        p.add(RectShape::filled(wash, k, c.gamma_multiply(0.42 * lit.a)).with_blur_width(k * 2.4));
    }
    glow_rect(p, edge.translate(vec2(0.0, -thick * 0.25)), thick * 0.25, lit);
    p.add(Shape::convex_polygon(vec![back[0], back[1], front[1], front[0]], Color32::from_rgb(0x25, 0x25, 0x2D), Stroke::new(1.0, white(o * 0.6))));
    let face = Rect::from_min_size(front[0], vec2(front[1].x - front[0].x, thick));
    p.rect_filled(face, thick * 0.3, Color32::from_rgb(0x33, 0x33, 0x3D));
}

/// Escritorio con la tira por detrás del tablero. 270×130.
pub fn desk(p: &Painter, x: Xf, lit: Lit, o: f32) {
    for lx in [30.0, 230.0] {
        p.rect_filled(x.r(lx, 70.0, 10.0, 54.0), x.l(2.0), MID);
    }
    tabletop(p, [x.p(34.0, 42.0), x.p(236.0, 42.0)], [x.p(8.0, 68.0), x.p(262.0, 68.0)], x.l(8.0), lit, o);
}

/// Dibuja una pieza sola centrada en `rect` (la «foto» de las tarjetas).
pub fn draw(p: &Painter, part: Part, rect: Rect, lit: Lit, o: f32) {
    let (w, h) = size(part);
    let x = Xf::fit(rect, w, h);
    match part {
        Part::Gpu => gpu(p, x, lit, o),
        Part::Board => board(p, x, lit, o),
        Part::Aio => radiator(p, x, lit, o),
        Part::Kb => keyboard(p, x, lit, o),
        Part::Ds4 => ds4(p, x, lit, o),
        Part::Mouse => mouse(p, x, o),
        Part::Head => headset(p, x, o),
        Part::Ram => ram(p, x, o),
        Part::Strip => desk(p, x, lit, o),
    }
}

/// Color del disipador: oscuro y teñido con la luz, como hace MSI Center.
pub fn hole_colour(lit: Lit) -> Color32 {
    let base = Color32::from_rgb(30, 31, 36);
    lit.color.map_or(base, |c| base.lerp_to_gamma(c, 0.55 * lit.a.clamp(0.0, 1.0)))
}

/// Pinta el disipador detrás de la foto de la placa, que ocupa `img`. `hole` es el hueco de la
/// foto en fracciones (ver `photos::hole`); la propia foto recorta el rectángulo a su forma.
pub fn board_hole(p: &Painter, img: Rect, lit: Lit, hole: [f32; 4]) {
    let at = |x: f32, y: f32| img.min + vec2(x * img.width(), y * img.height());
    p.rect_filled(Rect::from_min_max(at(hole[0], hole[1]), at(hole[2], hole[3])), 0.0, hole_colour(lit));
}

/// Lo que ocupa una casilla de la escena.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub part: Part,
    /// Salida de luz, si es solo una parte del aparato.
    pub zone: Option<&'static str>,
    pub pic: Pic,
    /// Vacío: el nombre del aparato.
    pub name: String,
}

impl From<Part> for Item {
    fn from(part: Part) -> Item {
        Item { part, zone: None, pic: Pic::Photo, name: String::new() }
    }
}

/// Imagen de una casilla.
#[derive(Clone, Copy)]
pub enum Photo {
    Flat(TextureId, Vec2),
    /// La pieza apagada y, encima, su luz teñida.
    Lit([TextureId; 2], Vec2),
}

/// Escena de todo el equipo: dos filas de casillas iguales, la torre a la izquierda y
/// los periféricos a la derecha.
pub struct Scene {
    r: Rect,
    /// Aire de más entre los aparatos y la mesa.
    air: f32,
    tower: Vec<Item>,
}

const TOWER: [Part; 4] = [Part::Aio, Part::Ram, Part::Board, Part::Gpu];
const DESK: [Part; 4] = [Part::Head, Part::Ds4, Part::Kb, Part::Mouse];
/// Hueco entre casillas, entre los dos grupos y alto del rótulo de cada grupo.
const SEP: f32 = 10.0;
const GROUP: f32 = 26.0;
const TITLE: f32 = 26.0;
/// Alto de la mesa, que va debajo de todo a lo ancho.
const DESK_H: f32 = 58.0;

impl Scene {
    pub fn new(r: Rect, air: f32) -> Scene {
        Scene { r, air, tower: TOWER.map(Item::from).to_vec() }
    }

    /// Con las piezas de la torre que se iluminan por separado, cada una en su casilla.
    pub fn split(r: Rect, air: f32, slots: &[Slot]) -> Scene {
        let item = |s: &Slot| Item { part: s.part, zone: s.zone, pic: s.pic, name: s.name.clone() };
        // Primero lo que lleva luz de ambiente y luego lo de la placa: cada fila queda llena.
        let rank = |i: &Item| match (i.pic, i.part) {
            (Pic::Front, _) => 0,
            (Pic::Radiator, _) => 1,
            (Pic::Pump, _) => 2,
            (_, Part::Ram) => 3,
            (_, Part::Board) if i.pic == Pic::Photo => 4,
            (_, Part::Gpu) => 5,
            _ => 6,
        };
        let mut tower: Vec<Item> = slots.iter().filter(|s| TOWER.contains(&s.part)).map(item).collect();
        tower.sort_by_key(rank);
        Scene { r, air, tower }
    }

    /// Todo lo que hay, con la mesa al final.
    pub fn items(&self) -> Vec<Item> {
        self.tower.iter().cloned().chain(DESK.map(Item::from)).chain([Part::Strip.into()]).collect()
    }

    /// Casilla de una pieza.
    pub fn spot(&self, item: &Item) -> Rect {
        if item.part == Part::Strip {
            return Rect::from_min_max(Pos2::new(self.r.left(), self.r.bottom() - DESK_H), self.r.max);
        }
        let cols = self.tower.len().div_ceil(2).max(2);
        let w = (self.r.width() - cols as f32 * SEP - GROUP) / (cols + 2) as f32;
        let h = (self.r.height() - TITLE - 2.0 * SEP - self.air - DESK_H) / 2.0;
        let (at, x0, cols) = match self.tower.iter().position(|i| i == item) {
            Some(i) => (i, 0.0, cols),
            None => (DESK.iter().position(|p| *p == item.part).unwrap_or(0), cols as f32 * (w + SEP) - SEP + GROUP, 2),
        };
        let (col, row) = (at % cols, at / cols);
        Rect::from_min_size(Pos2::new(self.r.left() + x0 + col as f32 * (w + SEP), self.r.top() + TITLE + row as f32 * (h + SEP)), vec2(w, h))
    }

    /// La pieza bajo el puntero.
    pub fn hit(&self, pos: Pos2) -> Option<Item> {
        self.items().into_iter().find(|i| self.spot(i).contains(pos))
    }

    /// `look(part)` da su luz y su realce (0,16 normal, más al pasar o seleccionar); `photo(part)`
    /// su foto real y su tamaño (si no hay, se usa el dibujo de reserva); `name(part)` su nombre.
    pub fn paint(
        &self,
        p: &Painter,
        look: impl Fn(&Item) -> (Lit, f32),
        ink: Color32,
        name: impl Fn(Part) -> &'static str,
        photo: impl Fn(&Item) -> Option<Photo>,
        hole: Option<[f32; 4]>,
    ) {
        use crate::theme::{font, W};
        use eframe::egui::Align2;
        for (label, first) in [("TORRE", self.tower[0].clone()), ("PERIFÉRICOS", DESK[0].into())] {
            let at = Pos2::new(self.spot(&first).left() + 2.0, self.r.top() + 8.0);
            p.text(at, Align2::LEFT_CENTER, label, font(11.0, W::Semi), ink);
        }
        for item in self.items() {
            let part = item.part;
            let spot = self.spot(&item);
            let (lit, o) = look(&item);
            let title = if item.name.is_empty() { name(part) } else { &item.name };
            let k = ((o - 0.16) / 0.44).clamp(0.0, 1.0);
            if part == Part::Strip {
                let (l, r, y) = (spot.left(), spot.right(), spot.top());
                tabletop(p, [Pos2::new(l + 26.0, y + 14.0), Pos2::new(r - 26.0, y + 14.0)], [Pos2::new(l + 2.0, y + 28.0), Pos2::new(r - 2.0, y + 28.0)], 5.0, lit, o);
                p.text(Pos2::new(spot.center().x, y + 46.0), Align2::CENTER_CENTER, title, font(12.0, W::Regular), white(0.8 + 0.2 * k));
                continue;
            }
            // Sin marco: las piezas van sueltas y solo se ilumina un poco la señalada o elegida.
            if k > 0.0 {
                p.add(RectShape::filled(spot.shrink(14.0), 24.0, white(0.09 * k)).with_blur_width(28.0));
            }
            let area = Rect::from_min_max(spot.min + vec2(8.0, 4.0), spot.max - vec2(8.0, 34.0));
            // Resplandor del color que tiene puesto, detrás de la foto.
            if let Some(col) = lit.color {
                let halo = Rect::from_center_size(area.center(), area.size() * 0.5);
                p.add(RectShape::filled(halo, 24.0, col.gamma_multiply(0.34 * lit.a)).with_blur_width(40.0));
            }
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            match photo(&item) {
                Some(Photo::Lit([base, light], size)) => {
                    let s = (area.width() / size.x).min(area.height() / size.y);
                    let r = Rect::from_center_size(area.center(), size * s);
                    p.image(base, r, uv, Color32::WHITE);
                    if let Some(col) = lit.color {
                        p.image(light, r, uv, col.gamma_multiply(lit.a));
                    }
                }
                Some(Photo::Flat(tex, size)) => {
                    let s = (area.width() / size.x).min(area.height() / size.y);
                    let r = Rect::from_center_size(area.center(), size * s);
                    if let (Part::Board, Some(hole)) = (part, hole) {
                        board_hole(p, r, lit, hole);
                    }
                    p.image(tex, r, uv, Color32::WHITE);
                }
                None => draw(p, part, area, lit, o),
            }
            p.text(Pos2::new(spot.center().x, spot.bottom() - 20.0), Align2::CENTER_CENTER, title, font(12.0, W::Regular), white(0.8));
            // Raya con el color real de su luz (la foto de catálogo trae sus propios colores).
            if Part::LIT.contains(&part) {
                glow_rect(p, Rect::from_center_size(Pos2::new(spot.center().x, spot.bottom() - 7.0), vec2(36.0, 3.0)), 1.5, lit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn scene_is_a_grid_of_equal_cells() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(700.0, 340.0));
        let s = Scene::new(area, 30.0);
        let slot = |part, pic| Slot { part, zone: None, name: format!("{pic:?}"), pic };
        let seven = [slot(Part::Gpu, Pic::Photo), slot(Part::Board, Pic::Holder), slot(Part::Board, Pic::Front), slot(Part::Board, Pic::Photo), slot(Part::Ram, Pic::Photo), slot(Part::Aio, Pic::Pump), slot(Part::Aio, Pic::Radiator), slot(Part::Kb, Pic::Photo)];
        for (s, n) in [(s, 9), (Scene::split(area, 30.0, &seven), 12)] {
            let items = s.items();
            let all: Vec<Rect> = items.iter().map(|i| s.spot(i)).collect();
            assert_eq!(all.len(), n);
            for (i, a) in all.iter().enumerate() {
                assert!(i == n - 1 || (a.size() - all[0].size()).length() < 0.01, "todas iguales");
                assert!(area.expand(0.01).contains_rect(*a), "{a:?} se sale");
                assert!(all[i + 1..].iter().all(|b| !a.intersects(*b)), "se pisan");
                assert_eq!(s.hit(a.center()).as_ref(), Some(&items[i]));
            }
            let (tower, desk) = (&all[..n - 5], &all[n - 5..n - 1]);
            assert!(tower.iter().all(|t| desk.iter().all(|d| t.right() < d.left())), "torre a la izquierda, periféricos a la derecha");
            assert!((tower.last().unwrap().top() - tower[0].top() - all[0].height() - SEP).abs() < 0.01, "dos filas");
            assert!((all[n - 1].width() - area.width()).abs() < 0.01 && all[..n - 1].iter().all(|r| r.bottom() <= all[n - 1].top()), "la mesa, debajo de todo");
        }
        let s = Scene::new(area, 30.0);
        assert_eq!(s.hit(pos2(0.0, 0.0)), None);
    }

    #[test]
    fn fit_keeps_aspect_and_centres() {
        let x = Xf::fit(Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0)), 100.0, 100.0);
        assert_eq!(x.s, 1.0);
        assert_eq!(x.o, pos2(50.0, 0.0));
    }

}
