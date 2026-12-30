//! Qué respuestas de la tira deja pasar el cortafuegos a un programa sin permiso. Solo pregunta.
use hub_devices::govee::{LanLink, Link};
fn main() {
    let mut l = LanLink::default();
    for i in 0..3 {
        let t = std::time::Instant::now();
        let f = l.find();
        println!("{i} buscar: {f} en {} ms", t.elapsed().as_millis());
        println!("  estado ya: {:?}", l.report());
        std::thread::sleep(std::time::Duration::from_secs(4));
        println!("  estado a los 4 s: {:?}", l.report());
    }
}
