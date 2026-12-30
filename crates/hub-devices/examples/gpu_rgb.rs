//! Uso: gpu_rgb [--dry-run] ["#RRGGBB"]
//! Sin --dry-run solo actúa si la tarjeta es la admitida, Gigabyte Control Center está cerrado y la firma coincide.
use hub_core::{Device, Effect, Lighting, Rgb};
use hub_devices::gigabyte_gpu::{GigabyteGpuRgb, SUPPORTED};
use hub_devices::nvapi_i2c::DryRunI2c;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dry = args.iter().any(|a| a == "--dry-run");
    let color = args.iter().find(|a| a.starts_with('#')).map(|c| Rgb::from_hex(c).expect("color")).unwrap_or(Rgb::new(0, 0xFF, 0));
    match hub_devices::nvapi_i2c::NvApiI2c::open() {
        Some((_, ids)) => println!("PCI {:04X}:{:04X} sub {:04X}:{:04X} — admitida: {}", ids.0, ids.1, ids.2, ids.3, ids == SUPPORTED),
        None => println!("NVAPI no disponible"),
    }
    let l = Lighting { effect: Effect::Static, color, brightness: 100 };
    let mut dev = if dry {
        let bus = DryRunI2c { label: "gpu-gigabyte".into(), log: hub_devices::transport::dryrun_log_path(), probe_answer: vec![0xAB, 0x10, 0x52, 0x07] };
        GigabyteGpuRgb::verify(Box::new(bus), Box::new(hub_devices::conflict::SystemProcesses))
    } else {
        hub_devices::gigabyte_gpu::detect_gigabyte_gpu(false)
    };
    match dev.as_mut() {
        Some(d) => println!("luces: {:?}", d.set_lighting(&l)),
        None => println!("sin control (no admitida, firma distinta o Gigabyte Control Center abierto)"),
    }
}
