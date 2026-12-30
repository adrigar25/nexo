//! Solo lectura: comprueba que la placa devuelve el informe 0x52 de 185 bytes.
fn main() {
    let infos = hub_devices::transport::enumerate_hid();
    let info = infos.iter().find(|i| i.vid == 0x1462 && i.pid == 0x7C56 && i.usage_page == 1 && i.usage == 0).expect("no encontrada");
    let mut t = hub_devices::transport::open_hid(info, true).expect("abrir");
    match t.get_feature(0x52, 185) {
        Ok(r) => {
            println!("leídos {} bytes, id {:#04x}", r.len(), r[0]);
            for (n, o) in [("J_RGB_1", 1), ("J_RAINBOW_1", 31), ("J_RAINBOW_2", 42), ("ON_BOARD", 74)] {
                println!("{n:12} {:02X?}", &r[o..o + 10]);
            }
            println!("save_data {}", r[184]);
        }
        Err(e) => println!("error: {e}"),
    }
}
