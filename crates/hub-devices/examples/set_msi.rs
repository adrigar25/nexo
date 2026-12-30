//! Uso: set_msi [--dry-run] "#RRGGBB" [static|breathing|color_cycle|off] [brillo]
use hub_core::{Device, Effect, Lighting, Rgb};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dry = args.iter().any(|a| a == "--dry-run");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--dry-run").collect();
    let color = Rgb::from_hex(rest.first().map(|s| s.as_str()).unwrap_or("#FF6A1A")).expect("color");
    let effect = match rest.get(1).map(|s| s.as_str()) {
        Some("breathing") => Effect::Breathing,
        Some("color_cycle") => Effect::ColorCycle,
        Some("off") => Effect::Off,
        _ => Effect::Static,
    };
    let brightness = rest.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
    let infos = hub_devices::transport::enumerate_hid();
    let mut d = hub_devices::msi::detect_msi(&infos, dry).expect("placa MSI no encontrada");
    match d.set_lighting(&Lighting { effect, color, brightness }) {
        Ok(()) => println!("ok ({})", if dry { "en seco" } else { "enviado" }),
        Err(e) => println!("error: {e}"),
    }
}
