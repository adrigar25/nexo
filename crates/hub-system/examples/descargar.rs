//! Descarga la última versión publicada en la carpeta que se le diga y la comprueba. No instala nada.
use hub_system::selfupdate::{download, latest};
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("carpeta"));
    let m = latest().expect("última versión");
    println!("{} {:?}", m.version, m.notes);
    println!("{:?}", download(&dir, &m));
}
