/// Marca de Nexo en RGBA de `n`×`n`: dos anillos blancos enlazados, sin recuadro.
/// Sin dependencias: `build.rs` de la ventana incluye este archivo para hacer el icono del .exe.
pub fn mark_rgba(n: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; n * n * 4];
    let f = n as f32;
    let k = f / 64.0;
    for y in 0..n {
        for x in 0..n {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let ring = |cx: f32, a: f32| {
                let dist = ((px - cx).hypot(py - f / 2.0) - 17.0 * k).abs();
                ((2.4 * k + 0.5) - dist).clamp(0.0, 1.0) * a
            };
            let w = ring(f / 2.0 - 9.0 * k, 1.0).max(ring(f / 2.0 + 9.0 * k, 0.6));
            let i = (y * n + x) * 4;
            rgba[i..i + 3].fill(255);
            rgba[i + 3] = (w * 255.0).round() as u8;
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_is_white_rings_on_nothing() {
        let px = |x: usize, y: usize| {
            let m = mark_rgba(64);
            let i = (y * 64 + x) * 4;
            [m[i], m[i + 1], m[i + 2], m[i + 3]]
        };
        assert_eq!(px(2, 2)[3], 0, "sin recuadro: la esquina es transparente");
        assert_eq!(px(32, 5)[3], 0, "fuera de los anillos no hay nada");
        assert_eq!(px(32, 32)[3], 0, "en el centro tampoco");
        assert_eq!(px(6, 32), [255, 255, 255, 255], "el anillo izquierdo es blanco pleno");
    }
}
