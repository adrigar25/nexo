//! Fotos reales de los aparatos, sacadas de las carpetas de sus programas oficiales.
//! No se copian: si se desinstala el programa, la tarjeta vuelve al dibujo.

use crate::art::Part;
use crate::tower::Pic;
use std::path::PathBuf;

/// Dónde guarda cada programa oficial la foto de ese modelo exacto, por orden de preferencia.
pub fn candidates(part: Part) -> Vec<PathBuf> {
    const MB: &str = r"Mystic Light\images\MiddleZone\Style_Button_MB\msi-MPG_B550_GAMING_PLUS.png";
    let list: Vec<String> = match part {
        Part::Board => vec![format!(r"C:\ProgramData\MSI\MSI Center\{MB}"), format!(r"C:\Program Files (x86)\MSI\MSI Center\{MB}")],
        _ => vec![],
    };
    list.into_iter().map(PathBuf::from).collect()
}

/// Foto oficial que va dentro del programa (descargada de la web de la marca).
pub fn embedded(part: Part) -> Option<&'static [u8]> {
    Some(match part {
        Part::Gpu => include_bytes!("../fotos/grafica.png"),
        Part::Aio => include_bytes!("../fotos/refrigeracion.jpg"),
        Part::Kb => include_bytes!("../fotos/teclado.jpg"),
        Part::Ds4 => include_bytes!("../fotos/mando.png"),
        Part::Mouse => include_bytes!("../fotos/raton.png"),
        Part::Head => include_bytes!("../fotos/cascos.png"),
        Part::Ram => include_bytes!("../fotos/memoria.webp"),
        Part::Board => include_bytes!("../fotos/placa.webp"),
        // La mesa se dibuja, con su luz de verdad.
        Part::Strip => return None,
    })
}

/// Retrato de una pieza que no tiene foto propia (sale de la réplica 3D, ver `pc3d/portrait.rs`):
/// la pieza apagada y, aparte, su luz en blanco para teñirla del color que tenga puesto.
pub fn portrait(pic: Pic) -> Option<[&'static [u8]; 2]> {
    Some(match pic {
        Pic::Photo => return None,
        Pic::Front => [include_bytes!("../fotos/delanteros.png"), include_bytes!("../fotos/delanteros-luz.png")],
        Pic::Radiator => [include_bytes!("../fotos/radiador.png"), include_bytes!("../fotos/radiador-luz.png")],
        Pic::Pump => [include_bytes!("../fotos/bomba.png"), include_bytes!("../fotos/bomba-luz.png")],
        Pic::Holder => [include_bytes!("../fotos/soporte.png"), include_bytes!("../fotos/soporte-luz.png")],
    })
}

/// Las dos capas de un retrato, recortadas a la pieza; la de luz va lista para sumarse a lo de debajo.
pub fn layers(pic: Pic) -> Option<[eframe::egui::ColorImage; 2]> {
    use eframe::egui::{Color32, ColorImage};
    let [base, light] = portrait(pic)?.map(|b| image::load_from_memory(b).ok().map(|i| i.to_rgba8()));
    let (base, light) = (base?, light?);
    let (mut lo, mut hi) = ([u32::MAX; 2], [0; 2]);
    for (x, y, p) in base.enumerate_pixels() {
        if p.0[3] > 8 {
            lo = [lo[0].min(x), lo[1].min(y)];
            hi = [hi[0].max(x + 1), hi[1].max(y + 1)];
        }
    }
    let cut = |img: &image::RgbaImage, f: fn([u8; 4]) -> Color32| {
        let px = image::imageops::crop_imm(img, lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]).to_image();
        ColorImage::new([px.width() as usize, px.height() as usize], px.pixels().map(|p| f(p.0)).collect())
    };
    Some([cut(&base, |p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3])), cut(&light, |p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], 0))])
}

/// La primera que exista.
pub fn first_existing(list: &[PathBuf]) -> Option<PathBuf> {
    list.iter().find(|p| p.is_file()).cloned()
}

/// Deja la foto lista para una tarjeta oscura: quita el fondo liso si lo trae (blanco de catálogo),
/// recorta los márgenes vacíos y la reduce con calidad para que quepa en la caja.
#[cfg(test)]
pub fn prepare(img: image::RgbaImage, max_w: u32, max_h: u32) -> image::RgbaImage {
    prepare_with(img, max_w, max_h, false)
}

/// Como `prepare`; con `holes`, también vacía el fondo que queda encerrado dentro del producto
/// (el hueco entre dos tubos, por ejemplo). Solo para fotos donde el producto no tiene blanco propio.
pub fn prepare_with(mut img: image::RgbaImage, max_w: u32, max_h: u32, holes: bool) -> image::RgbaImage {
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return img;
    }
    // Fondo liso: solo si la foto no trae ya transparencia. Se vacía desde los bordes hacia dentro,
    // así el blanco encerrado dentro del producto se queda.
    if img.pixels().all(|p| p.0[3] == 255) {
        // Fondo de catálogo: claro y sin color, aunque cambie poco a poco (sombras suaves).
        let span = |p: &[u8; 4]| p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap();
        let light = |p: &[u8; 4]| *p[..3].iter().min().unwrap() >= 185 && span(p) <= 28;
        let mut stack: Vec<(u32, u32)> = vec![];
        for x in 0..w {
            stack.extend([(x, 0), (x, h - 1)]);
        }
        for y in 0..h {
            stack.extend([(0, y), (w - 1, y)]);
        }
        if holes {
            // Fondo encerrado: todo lo que sea casi idéntico al color de la esquina.
            let bg = img.get_pixel(0, 0).0;
            stack.extend(img.enumerate_pixels().filter(|(_, _, p)| (0..3).all(|i| p.0[i].abs_diff(bg[i]) <= 8)).map(|(x, y, _)| (x, y)));
        }
        while let Some((x, y)) = stack.pop() {
            let p = img.get_pixel(x, y).0;
            if p[3] == 0 || !light(&p) {
                continue;
            }
            img.put_pixel(x, y, image::Rgba([p[0], p[1], p[2], 0]));
            if x > 0 { stack.push((x - 1, y)); }
            if y > 0 { stack.push((x, y - 1)); }
            if x + 1 < w { stack.push((x + 1, y)); }
            if y + 1 < h { stack.push((x, y + 1)); }
        }
        // Halo: el borde donde el producto se mezcla con el fondo queda gris claro; se quita.
        let pale = |p: &[u8; 4]| *p[..3].iter().min().unwrap() >= 90 && span(p) <= 40;
        for _ in 0..4 {
            let edge: Vec<(u32, u32)> = img
                .enumerate_pixels()
                .filter(|(x, y, p)| {
                    p.0[3] != 0
                        && pale(&p.0)
                        && [(x.wrapping_sub(1), *y), (x + 1, *y), (*x, y.wrapping_sub(1)), (*x, y + 1)]
                            .iter()
                            .any(|&(nx, ny)| nx >= w || ny >= h || img.get_pixel(nx, ny).0[3] == 0)
                })
                .map(|(x, y, _)| (x, y))
                .collect();
            for (x, y) in edge {
                img.get_pixel_mut(x, y).0[3] = 0;
            }
        }
    } else {
        // Ya viene recortada: lo medio transparente es sombra o reflejo del suelo, fuera.
        for p in img.pixels_mut() {
            if p.0[3] < 252 {
                p.0[3] = 0;
            }
        }
    }
    // Recorte a lo que se ve.
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p.0[3] > 8 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    if x1 > x0 && y1 > y0 {
        img = image::imageops::crop_imm(&img, x0, y0, x1 - x0, y1 - y0).to_image();
    }
    let k = (max_w as f32 / img.width() as f32).min(max_h as f32 / img.height() as f32);
    if k < 1.0 {
        let (nw, nh) = ((img.width() as f32 * k).round().max(1.0) as u32, (img.height() as f32 * k).round().max(1.0) as u32);
        img = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Lanczos3);
    }
    img
}

/// Foto lista para dibujar (ancho, alto, RGBA): primero la oficial que va dentro del programa;
/// si no hay, la que guarde en el PC el programa de la marca.
pub fn load(part: Part, max_w: u32, max_h: u32) -> Option<(usize, usize, Vec<u8>)> {
    let img = match embedded(part) {
        Some(bytes) => image::load_from_memory(bytes).ok()?,
        None => image::open(first_existing(&candidates(part))?).ok()?,
    };
    let img = prepare_with(img.to_rgba8(), max_w, max_h, part == Part::Aio);
    Some((img.width() as usize, img.height() as usize, img.into_raw()))
}

/// Hueco más grande encerrado dentro de la foto (zona transparente que no toca el borde),
/// como `[x0, y0, x1, y1]` en fracciones de la imagen. En la placa es el disipador.
pub fn hole(w: usize, h: usize, rgba: &[u8]) -> Option<[f32; 4]> {
    let clear = |i: usize| rgba[i * 4 + 3] < 128;
    // 0 = sin visitar, 1 = visitado.
    let mut seen = vec![false; w * h];
    let flood = |start: usize, seen: &mut Vec<bool>| -> (usize, [usize; 4]) {
        let (mut n, mut bb, mut stack) = (0, [usize::MAX, usize::MAX, 0, 0], vec![start]);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            n += 1;
            bb = [bb[0].min(x), bb[1].min(y), bb[2].max(x + 1), bb[3].max(y + 1)];
            let mut go = |j: usize| {
                if !seen[j] && clear(j) {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 { go(i - 1) }
            if x + 1 < w { go(i + 1) }
            if y > 0 { go(i - w) }
            if y + 1 < h { go(i + w) }
        }
        (n, bb)
    };
    // Lo que toca el borde es el exterior, no un hueco.
    for i in (0..w * h).filter(|i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1) {
        if !seen[i] && clear(i) {
            flood(i, &mut seen);
        }
    }
    let mut best: Option<(usize, [usize; 4])> = None;
    for i in 0..w * h {
        if !seen[i] && clear(i) {
            let found = flood(i, &mut seen);
            if best.is_none_or(|b| found.0 > b.0) {
                best = Some(found);
            }
        }
    }
    best.map(|(_, b)| [b[0] as f32 / w as f32, b[1] as f32 / h as f32, b[2] as f32 / w as f32, b[3] as f32 / h as f32])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_biggest_enclosed_gap() {
        let (w, h) = (40usize, 30usize);
        let mut px = vec![0u8; w * h * 4];
        let mut set = |x: usize, y: usize, a: u8| px[(y * w + x) * 4 + 3] = a;
        for y in 5..25 {
            for x in 5..35 {
                set(x, y, 255);
            }
        }
        for y in 10..20 {
            for x in 20..30 {
                set(x, y, 0); // el hueco
            }
        }
        set(8, 8, 0); // un agujerito de tornillo: no cuenta
        assert_eq!(hole(w, h, &px), Some([20.0 / 40.0, 10.0 / 30.0, 30.0 / 40.0, 20.0 / 30.0]));
        assert_eq!(hole(w, h, &vec![255u8; w * h * 4]), None, "sin hueco");
    }

    #[test]
    fn catalogue_background_is_removed_and_margins_trimmed() {
        let mut img = image::RgbaImage::from_pixel(100, 100, image::Rgba([250, 250, 250, 255]));
        for y in 45..55 {
            for x in 40..60 {
                img.put_pixel(x, y, image::Rgba([200, 10, 10, 255]));
            }
        }
        let out = prepare(img, 1000, 1000);
        assert_eq!((out.width(), out.height()), (20, 10));
        assert!(out.pixels().all(|p| p.0 == [200, 10, 10, 255]));
    }

    #[test]
    fn soft_shadow_under_the_product_is_dropped() {
        let mut img = image::RgbaImage::from_pixel(80, 80, image::Rgba([0, 0, 0, 0]));
        for y in 20..50 {
            for x in 20..60 {
                img.put_pixel(x, y, image::Rgba([30, 30, 30, 255]));
            }
        }
        for y in 50..70 {
            for x in 10..70 {
                img.put_pixel(x, y, image::Rgba([200, 200, 200, 110]));
            }
        }
        let out = prepare(img, 1000, 1000);
        assert_eq!((out.width(), out.height()), (40, 30), "solo queda el producto");
    }

    #[test]
    fn uneven_light_background_and_its_fringe_go_too() {
        // Fondo gris claro que cambia poco a poco (como un catálogo con sombra suave).
        let mut img = image::RgbaImage::from_fn(100, 100, |x, _| {
            let v = 250 - (x / 4) as u8;
            image::Rgba([v, v, v, 255])
        });
        for y in 30..70 {
            for x in 30..70 {
                img.put_pixel(x, y, image::Rgba([20, 20, 20, 255]));
            }
        }
        // Halo de mezcla entre producto y fondo.
        for i in 29..71 {
            for (x, y) in [(i, 29), (i, 70), (29, i), (70, i)] {
                img.put_pixel(x, y, image::Rgba([150, 150, 150, 255]));
            }
        }
        let out = prepare(img, 1000, 1000);
        assert!(out.width() <= 40 && out.width() >= 36, "{}", out.width());
        assert!(out.pixels().all(|p| p.0[3] == 0 || p.0[0] < 60), "no queda nada claro");
    }

    #[test]
    fn enclosed_background_goes_when_asked() {
        let mut img = image::RgbaImage::from_pixel(60, 60, image::Rgba([255, 255, 255, 255]));
        for y in 10..50 {
            for x in 10..50 {
                let ring = !(20..40).contains(&x) || !(20..40).contains(&y);
                img.put_pixel(x, y, image::Rgba(if ring { [20, 20, 20, 255] } else { [252, 252, 252, 255] }));
            }
        }
        let out = prepare_with(img, 1000, 1000, true);
        assert_eq!((out.width(), out.height()), (40, 40));
        assert_eq!(out.get_pixel(20, 20).0[3], 0, "el hueco se vacía");
        assert_eq!(out.get_pixel(5, 5).0, [20, 20, 20, 255], "el producto se queda");
    }

    #[test]
    fn white_parts_inside_the_product_are_kept() {
        let mut img = image::RgbaImage::from_pixel(60, 60, image::Rgba([255, 255, 255, 255]));
        for y in 10..50 {
            for x in 10..50 {
                let ring = !(20..40).contains(&x) || !(20..40).contains(&y);
                img.put_pixel(x, y, image::Rgba(if ring { [20, 20, 20, 255] } else { [255, 255, 255, 255] }));
            }
        }
        let out = prepare(img, 1000, 1000);
        assert_eq!((out.width(), out.height()), (40, 40));
        assert_eq!(out.get_pixel(20, 20).0, [255, 255, 255, 255], "el blanco encerrado no es fondo");
    }

    /// Hoja de contacto sobre fondo oscuro para revisar los recortes a ojo: `NEXO_FOTOS=ruta.png`.
    #[test]
    #[ignore = "escribe un PNG para mirarlo"]
    fn contact_sheet() {
        let Ok(out) = std::env::var("NEXO_FOTOS") else { return };
        let mut sheet = image::RgbaImage::from_pixel(6 * 260, 190, image::Rgba([24, 25, 31, 255]));
        for (i, part) in [Part::Gpu, Part::Aio, Part::Kb, Part::Ds4, Part::Mouse, Part::Ram].into_iter().enumerate() {
            let (w, h, px) = load(part, 250, 180).unwrap();
            let img = image::RgbaImage::from_raw(w as u32, h as u32, px).unwrap();
            image::imageops::overlay(&mut sheet, &img, (i * 260 + 10) as i64, 10);
        }
        sheet.save(out).unwrap();
    }

    #[test]
    fn a_portrait_has_two_matching_layers_and_its_light_only_adds() {
        for pic in [Pic::Front, Pic::Radiator, Pic::Pump, Pic::Holder] {
            let [base, light] = layers(pic).unwrap();
            assert_eq!(base.resolution(), light.resolution(), "{pic:?}");
            assert!(light.pixels().iter().all(|p| p.a() == 0) && light.pixels().iter().any(|p| p.r() > 100), "{pic:?}");
            assert!(base.pixels().iter().any(|p| p.a() == 0) && base.pixels().iter().any(|p| p.a() > 250), "{pic:?}");
        }
        assert!(layers(Pic::Photo).is_none());
    }

    #[test]
    fn every_device_has_a_photo() {
        for part in Part::ALL.into_iter().filter(|p| *p != Part::Strip) {
            assert!(embedded(part).is_some() || !candidates(part).is_empty(), "{part:?}");
        }
    }

    #[test]
    fn board_photo_comes_from_msi_center() {
        let c = candidates(Part::Board);
        assert!(c.iter().any(|p| p.ends_with("msi-MPG_B550_GAMING_PLUS.png")), "{c:?}");
        assert!(candidates(Part::Ds4).is_empty(), "el mando no tiene programa oficial");
    }

    #[test]
    fn big_photos_are_shrunk_to_the_box_keeping_shape() {
        let big = image::RgbaImage::from_pixel(400, 200, image::Rgba([200, 10, 10, 200]));
        let out = prepare(big.clone(), 100, 100);
        assert_eq!((out.width(), out.height()), (100, 50));
        let out = prepare(big, 1000, 1000);
        assert_eq!((out.width(), out.height()), (400, 200), "las pequeñas no se agrandan");
    }

    #[test]
    fn first_existing_skips_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("b.png");
        std::fs::write(&real, b"x").unwrap();
        let list = vec![dir.path().join("a.png"), real.clone()];
        assert_eq!(first_existing(&list), Some(real));
        assert_eq!(first_existing(&list[..1]), None);
    }
}
