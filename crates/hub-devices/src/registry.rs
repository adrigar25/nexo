//! Todos los aparatos del PC y aplicación del perfil activo.

use crate::transport::enumerate_hid;
use crate::{cpu, disks, ds4, gigabyte_gpu, govee, gpu, lianli, logitech, msi, ozone, ram};
use hub_core::{Device, DeviceError, DeviceId, Effect, Profile, ProfileStore};
use std::collections::BTreeSet;

/// Orden fijo: GPU, luces de la GPU, CPU, discos, placa, memoria, refrigeración, ratón, cascos, teclado, mando, tira del escritorio.
pub fn detect_all(dry_run: bool) -> Vec<Box<dyn Device>> {
    let hid = enumerate_hid();
    let mut out: Vec<Box<dyn Device>> = Vec::new();
    if let Some(g) = gpu::detect_gpu() {
        out.push(Box::new(g));
    }
    if let Some(g) = gigabyte_gpu::detect_gigabyte_gpu(dry_run) {
        out.push(Box::new(g));
    }
    out.push(Box::new(cpu::Cpu::new()));
    for d in disks::detect_disks() {
        out.push(Box::new(d));
    }
    if let Some(m) = msi::detect_msi(&hid, dry_run) {
        out.push(Box::new(m));
    }
    if let Some(r) = ram::detect_ram(dry_run) {
        out.push(Box::new(r));
    }
    if let Some(l) = lianli::detect_lianli(&hid, dry_run) {
        out.push(Box::new(l));
    }
    out.extend(logitech::detect_logitech(&hid, dry_run));
    if let Some(o) = ozone::detect_ozone(&hid, dry_run) {
        out.push(Box::new(o));
    }
    if let Some(d) = ds4::detect_ds4(&hid, dry_run) {
        out.push(Box::new(d));
    }
    out.push(Box::new(govee::detect_strip(dry_run)));
    out
}

/// Aplica luces y ajustes del perfil activo a cada aparato. Un fallo no detiene a los demás.
/// Si un aparato no tiene el efecto pedido, usa el fijo (o apagado) con el mismo color.
pub fn apply_profile(devices: &mut [Box<dyn Device>], store: &ProfileStore, enabled: &BTreeSet<String>) -> Vec<(DeviceId, DeviceError)> {
    apply_profile_fading(devices, store, enabled, &[])
}

/// Como `apply_profile`, sin tocar la luz de los de `fading`: esos la cambian poco a poco aparte.
pub fn apply_profile_fading(devices: &mut [Box<dyn Device>], store: &ProfileStore, enabled: &BTreeSet<String>, fading: &[DeviceId]) -> Vec<(DeviceId, DeviceError)> {
    let mut errors = Vec::new();
    let Some(profile) = store.active_profile() else { return errors };
    for d in devices.iter_mut() {
        let id = d.id();
        let settings_first = d.new_profile();
        if settings_first {
            load_settings(d, profile, &mut errors);
        }
        let effects = d.lighting_effects();
        if !effects.is_empty() && !fading.contains(&id) && hub_core::config::allowed(enabled, id.as_str()) {
            let own = |id: &DeviceId| {
                store.lighting_for(id).map(|mut l| {
                    if !effects.contains(&l.effect) {
                        l.effect = if effects.contains(&l.effect.native()) { l.effect.native() } else if effects.contains(&Effect::Static) { Effect::Static } else { effects[0] };
                    }
                    l
                })
            };
            let zones: Vec<_> = d.zones().iter().filter_map(|z| own(&DeviceId(format!("{}/{z}", id.as_str())))).collect();
            if let Some(l) = own(&id) {
                // Una luz para todo o, si alguna salida lleva la suya, una por salida.
                let one = zones.windows(2).all(|z| z[0] == z[1]);
                if let Err(e) = if one { d.set_lighting(zones.first().unwrap_or(&l)) } else { d.set_zones(&zones) } {
                    errors.push((id.clone(), e));
                    continue;
                }
            }
        }
        if !settings_first {
            load_settings(d, profile, &mut errors);
        }
    }
    errors
}

fn load_settings(d: &mut Box<dyn Device>, profile: &Profile, errors: &mut Vec<(DeviceId, DeviceError)>) {
    let id = d.id();
    for (k, v) in profile.settings.get(id.as_str()).into_iter().flatten() {
        if let Err(e) = d.apply_setting(k, v) {
            errors.push((id, e));
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::{DeviceStatus, Effect, Lighting, Profile, ProfileStore, Rgb, SettingValue};
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    type Log = Arc<Mutex<Vec<(String, String)>>>;

    struct Fake {
        id: &'static str,
        fail: bool,
        effects: &'static [Effect],
        log: Log,
    }
    impl Device for Fake {
        fn id(&self) -> DeviceId {
            DeviceId(self.id.into())
        }
        fn name(&self) -> String {
            self.id.into()
        }
        fn status(&self) -> DeviceStatus {
            DeviceStatus::Ok
        }
        fn lighting_effects(&self) -> &'static [Effect] {
            self.effects
        }
        fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
            if self.fail {
                return Err(DeviceError::Disconnected);
            }
            self.log.lock().unwrap().push((self.id.into(), format!("{:?} {}", l.effect, l.color.to_hex())));
            Ok(())
        }
        fn apply_setting(&mut self, key: &str, v: &SettingValue) -> Result<(), DeviceError> {
            self.log.lock().unwrap().push((self.id.into(), format!("{key}={v:?}")));
            Ok(())
        }
    }

    const ALL: &[Effect] = &[Effect::Static, Effect::Breathing, Effect::ColorCycle, Effect::Off];
    const STATIC_OFF: &[Effect] = &[Effect::Static, Effect::Off];

    fn store(effect: Effect) -> ProfileStore {
        let mut lighting = BTreeMap::new();
        lighting.insert("*".into(), Lighting { effect, color: Rgb::new(0xFF, 0, 0), brightness: 100 });
        let mut settings = BTreeMap::new();
        let mut mouse = BTreeMap::new();
        mouse.insert("dpi".to_string(), SettingValue::Int(800));
        settings.insert("c".to_string(), mouse);
        ProfileStore { active: "P".into(), profiles: vec![Profile { name: "P".into(), lighting, settings }] }
    }

    #[test]
    fn apply_profile_continues_after_error() {
        let log: Log = Default::default();
        let mut devs: Vec<Box<dyn Device>> = vec![
            Box::new(Fake { id: "a", fail: false, effects: ALL, log: log.clone() }),
            Box::new(Fake { id: "b", fail: true, effects: ALL, log: log.clone() }),
            Box::new(Fake { id: "c", fail: false, effects: ALL, log: log.clone() }),
        ];
        let errs = apply_profile(&mut devs, &store(Effect::Static), &BTreeSet::new());
        assert_eq!(errs, vec![(DeviceId("b".into()), DeviceError::Disconnected)]);
        let log = log.lock().unwrap().clone();
        assert!(log.contains(&("a".into(), "Static #FF0000".into())));
        assert!(log.contains(&("c".into(), "Static #FF0000".into())));
        assert!(log.contains(&("c".into(), "dpi=Int(800)".into())));
    }

    #[test]
    fn opt_in_devices_get_nothing_until_enabled() {
        let log: Log = Default::default();
        let mut devs: Vec<Box<dyn Device>> = vec![
            Box::new(Fake { id: "ozone-keyboard", fail: false, effects: ALL, log: log.clone() }),
            Box::new(Fake { id: "a", fail: false, effects: ALL, log: log.clone() }),
        ];
        apply_profile(&mut devs, &store(Effect::Static), &BTreeSet::new());
        assert_eq!(log.lock().unwrap().clone(), vec![("a".to_string(), "Static #FF0000".to_string())]);
        log.lock().unwrap().clear();
        apply_profile(&mut devs, &store(Effect::Static), &["ozone-keyboard".to_string()].into());
        assert_eq!(log.lock().unwrap().len(), 2);
    }

    #[test]
    fn fading_devices_keep_their_light_but_get_their_settings() {
        let log: Log = Default::default();
        let mut devs: Vec<Box<dyn Device>> = vec![Box::new(Fake { id: "c", fail: false, effects: ALL, log: log.clone() })];
        apply_profile_fading(&mut devs, &store(Effect::Static), &BTreeSet::new(), &[DeviceId("c".into())]);
        assert_eq!(log.lock().unwrap().clone(), vec![("c".to_string(), "dpi=Int(800)".to_string())]);
    }

    #[test]
    fn unsupported_effect_falls_back_to_static() {
        let log: Log = Default::default();
        let no_lights: &'static [Effect] = &[];
        let mut devs: Vec<Box<dyn Device>> = vec![
            Box::new(Fake { id: "mando", fail: false, effects: STATIC_OFF, log: log.clone() }),
            Box::new(Fake { id: "cpu", fail: false, effects: no_lights, log: log.clone() }),
        ];
        assert!(apply_profile(&mut devs, &store(Effect::Breathing), &BTreeSet::new()).is_empty());
        assert_eq!(log.lock().unwrap().clone(), vec![("mando".to_string(), "Static #FF0000".to_string())]);
    }
}
