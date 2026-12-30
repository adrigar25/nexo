// Hace el icono del .exe (Explorador, accesos directos, barra de tareas) con la marca de Nexo, y su ficha.
// También lo usa `nexo-agent`.
#[path = "../hub-system/src/mark.rs"]
#[allow(dead_code)]
mod mark;

use std::io::Write;

fn main() {
    embed("Nexo", "nexo.exe");
}

pub fn embed(name: &str, file: &str) {
    println!("cargo:rerun-if-changed=../nexo/build.rs");
    println!("cargo:rerun-if-changed=../hub-system/src/mark.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let sizes = [16usize, 20, 24, 32, 48, 64, 256];
    // ICO con imágenes BMP de 32 bits (BGRA de abajo arriba + máscara vacía).
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&n| {
            let rgba = mark::mark_rgba(n);
            let mut b = Vec::new();
            b.extend(40u32.to_le_bytes());
            b.extend((n as i32).to_le_bytes());
            b.extend((2 * n as i32).to_le_bytes());
            b.extend(1u16.to_le_bytes());
            b.extend(32u16.to_le_bytes());
            b.extend([0u8; 24]);
            for y in (0..n).rev() {
                for x in 0..n {
                    let i = (y * n + x) * 4;
                    b.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
                }
            }
            b.extend(vec![0u8; n.div_ceil(32) * 4 * n]);
            b
        })
        .collect();
    let mut ico = Vec::new();
    ico.extend([0u8, 0, 1, 0]);
    ico.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (n, img) in sizes.iter().zip(&images) {
        let side = if *n >= 256 { 0 } else { *n as u8 };
        ico.extend([side, side, 0, 0, 1, 0, 32, 0]);
        ico.extend((img.len() as u32).to_le_bytes());
        ico.extend((offset as u32).to_le_bytes());
        offset += img.len();
    }
    for img in &images {
        ico.extend(img);
    }
    let ico_path = out.join("nexo.ico");
    std::fs::write(&ico_path, ico).unwrap();
    let rc = out.join("nexo.rc");
    let mut f = std::fs::File::create(&rc).unwrap();
    writeln!(f, "1 ICON \"{}\"", ico_path.display().to_string().replace('\\', "/")).unwrap();
    // Sin esta ficha Windows enseña el nombre del archivo en vez del de la app.
    write!(
        f,
        "1 VERSIONINFO\nFILEVERSION 0,1,0,0\nPRODUCTVERSION 0,1,0,0\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"0C0A04B0\"\n  BEGIN\n   VALUE \"FileDescription\", \"{name}\\0\"\n   VALUE \"ProductName\", \"{name}\\0\"\n   VALUE \"FileVersion\", \"0.1.0\\0\"\n   VALUE \"OriginalFilename\", \"{file}\\0\"\n  END\n END\n BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x0C0A, 1200\n END\nEND\n"
    )
    .unwrap();
    drop(f);
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().expect("icono");
}
