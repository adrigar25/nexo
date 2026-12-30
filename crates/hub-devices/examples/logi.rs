//! Uso: logi [--set-dpi N]   (sin --set-dpi solo lee)
use hub_core::SettingValue;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let set = args.iter().position(|a| a == "--set-dpi").and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<i64>().ok());
    let infos = hub_devices::transport::enumerate_hid();
    let devs = hub_devices::logitech::detect_logitech(&infos, false);
    if devs.is_empty() {
        println!("ningún aparato Logitech encontrado");
    }
    for mut d in devs {
        println!("{} [{:?}]", d.name(), d.status());
        for s in d.sensors() {
            println!("  {}: {:?}", s.label, s.value);
        }
        for s in d.settings() {
            println!("  {} = {:?}  ({:?})", s.label, s.value, s.options);
        }
        if let (Some(v), "logi-mouse") = (set, d.id().as_str()) {
            println!("  cambiar DPI a {v}: {:?}", d.apply_setting("dpi", &SettingValue::Int(v)));
        }
        println!("  estado final: {:?}", d.status());
    }
}
