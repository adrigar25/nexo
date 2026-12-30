//! Diagnóstico: batería de los cascos PRO X 2 por el mismo camino que usa Nexo. Solo lee.
fn main() {
    let infos = hub_devices::transport::enumerate_hid();
    let mut all = hub_devices::logitech::detect_logitech(&infos, false);
    let h = all.iter_mut().find(|d| d.id().as_str() == "logi-headset").expect("cascos");
    for _ in 0..3 {
        println!("{:?} {:?}", h.sensors()[0].value, h.status());
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}
