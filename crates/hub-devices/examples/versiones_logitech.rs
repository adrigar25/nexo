//! Enseña la versión que llevan el ratón, el receptor y los cascos. No escribe nada en ellos.
fn main() {
    println!("{:?}", hub_devices::logitech::firmware::versions(false));
}
