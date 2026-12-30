//! Uso: ds4 [--dry-run] ["#RRGGBB"]  — lee la batería y, si se da un color, pone la barra de luz.
use hub_core::{Device, Effect, Lighting, Rgb};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dry = args.iter().any(|a| a == "--dry-run");
    let infos = hub_devices::transport::enumerate_hid();
    let Some(mut d) = hub_devices::ds4::detect_ds4(&infos, dry) else {
        println!("mando no encontrado (¿por cable?)");
        return;
    };
    println!("batería: {:?}", d.sensors()[0].value);
    if let Some(c) = args.iter().find(|a| a.starts_with('#')) {
        let color = Rgb::from_hex(c).expect("color");
        println!("barra de luz {c}: {:?}", d.set_lighting(&Lighting { effect: Effect::Static, color, brightness: 100 }));
    }
}
