//! Lista lo que detecta el registro (en seco: no escribe nada).
fn main() {
    let t = std::time::Instant::now();
    let devs = hub_devices::registry::detect_all(true);
    println!("{} aparatos en {} ms", devs.len(), t.elapsed().as_millis());
    for d in &devs {
        println!("  {:18} {:28} {:?}  luces: {}", d.id().as_str(), d.name(), d.status(), d.lighting_effects().len());
    }
}
