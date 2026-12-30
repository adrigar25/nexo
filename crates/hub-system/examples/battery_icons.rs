//! Dibuja los iconos de batería en ficheros RGBA para mirarlos: `battery_icons <carpeta> [tamaño]`.
use hub_core::battery::Charge;
use hub_system::battery_icon::{rgba, Kind};

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("carpeta"));
    let n = std::env::args().nth(2).and_then(|n| n.parse().ok()).unwrap_or(32);
    for (name, kind) in [("raton", Kind::Mouse), ("cascos", Kind::Headset)] {
        for (state, v) in [("no", None), ("80", Some(Charge::new(80, false))), ("15", Some(Charge::new(15, false))), ("15c", Some(Charge::new(15, true))), ("80c", Some(Charge::new(80, true)))] {
            std::fs::write(dir.join(format!("{name}-{state}.rgba")), rgba(n, kind, v)).unwrap();
        }
    }
}
