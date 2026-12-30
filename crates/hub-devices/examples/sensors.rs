//! Imprime los sensores reales de GPU, CPU y discos (dos lecturas, para que la CPU tenga uso).
use hub_core::Device;
fn show(d: &mut dyn Device) {
    let s: Vec<String> = d.sensors().iter().filter(|s| !s.label.starts_with("Núcleo")).map(|s| format!("{} {:?}", s.label, s.value.map(|v| (v * 10.0).round() / 10.0))).collect();
    println!("{} [{:?}]: {}", d.name(), d.status(), s.join(" · "));
}
fn main() {
    let mut devs: Vec<Box<dyn Device>> = Vec::new();
    match hub_devices::gpu::detect_gpu() {
        Some(g) => devs.push(Box::new(g)),
        None => println!("GPU: sin datos (NVML no carga)"),
    }
    let mut cpu = hub_devices::cpu::Cpu::new();
    let cores = cpu.sensors().iter().filter(|s| s.label.starts_with("Núcleo")).count();
    println!("CPU: {cores} hilos");
    devs.push(Box::new(cpu));
    for d in hub_devices::disks::detect_disks() {
        devs.push(Box::new(d));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    for d in devs.iter_mut() {
        show(d.as_mut());
    }
}
