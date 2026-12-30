//! Diagnóstico: pregunta la batería al ratón una vez por segundo. Solo lee.
use hub_devices::{logitech::detect_logitech, transport::enumerate_hid};
use std::time::Instant;

fn main() {
    let infos = enumerate_hid();
    for i in infos.iter().filter(|i| i.vid == 0x046D) {
        println!("{:04X} {:04X}:{:04X}", i.pid, i.usage_page, i.usage);
    }
    let mut all = detect_logitech(&infos, false);
    let Some(m) = all.iter_mut().find(|d| d.id().as_str() == "logi-mouse") else { return println!("sin receptor") };
    let start = Instant::now();
    while start.elapsed().as_secs() < 45 {
        let t = Instant::now();
        let v: Vec<_> = m.sensors().iter().map(|s| s.value).collect();
        println!("{:5.1}s {:4}ms {:?} {v:?}", start.elapsed().as_secs_f32(), t.elapsed().as_millis(), m.status());
        std::thread::sleep(std::time::Duration::from_millis(900));
    }
}
