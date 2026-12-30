//! Diagnóstico: qué funciones HID++ tiene el ratón (índice 1 del receptor C547).
use hub_devices::logitech::hidpp::HidppDevice;
use hub_devices::transport::{enumerate_hid, open_hid};
fn main() {
    let infos = enumerate_hid();
    let find = |u: u16| infos.iter().find(|i| i.vid == 0x046D && i.pid == 0xC547 && i.usage_page == 0xFF00 && i.usage == u).unwrap();
    let mut d = HidppDevice::new(open_hid(find(2), false).unwrap(), 1).with_short_reader(open_hid(find(1), false).unwrap());
    for (f, n) in [(0x1004, "batería unificada"), (0x1000, "batería"), (0x2201, "DPI"), (0x2202, "DPI extendido"), (0x8060, "frecuencia"), (0x8061, "frecuencia extendida"), (0x8100, "perfiles internos")] {
        let r = d.feature_index(f);
        println!("{f:#06x} {n:22} {r:?}");
        if let (Ok(Some(i)), 0x8060 | 0x8100) = (&r, f) {
            for func in [0u8, 1, 2] {
                println!("    función {func}: {:02X?}", d.call(*i, func, &[0]));
            }
        }
    }
}
