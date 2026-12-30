//! Prueba con la tira de verdad: `govee_probe <segundos>` hace una respiración y la deja como estaba.
use hub_core::{Device, Effect, Lighting, Rgb};
fn main() {
    let secs: f32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let mut d = hub_devices::govee::detect_strip(false);
    let t = std::time::Instant::now();
    while d.status() != hub_core::DeviceStatus::Ok && t.elapsed().as_secs() < 8 {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    println!("{:?} en {} ms", d.status(), t.elapsed().as_millis());
    if secs <= 0.0 {
        return;
    }
    let base = Lighting { effect: Effect::Static, color: Rgb::new(255, 222, 173), brightness: 100 };
    let t = std::time::Instant::now();
    while t.elapsed().as_secs_f32() < secs {
        let l = Lighting { effect: Effect::Breathing, color: Rgb::new(0, 120, 255), brightness: 100 };
        d.set_lighting(&hub_core::anim::frame(&l, t.elapsed().as_secs_f32()).unwrap()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    d.set_lighting(&base).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(3));
    println!("{:?} al acabar", d.status());
}
