//! Lista las interfaces HID presentes.
fn main() {
    let mut v = hub_devices::transport::enumerate_hid();
    v.sort_by_key(|i| (i.vid, i.pid, i.interface, i.usage_page, i.usage));
    for i in v {
        println!("{} if={} page={:04X} usage={:04X}", i.label(), i.interface, i.usage_page, i.usage);
    }
}
