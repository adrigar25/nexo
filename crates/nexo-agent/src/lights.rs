//! Que las luces no se queden de otro color.
//!
//! Al suspenderse el PC los aparatos pierden la corriente y olvidan el color (la gráfica vuelve al suyo
//! de fábrica). Un color fijo solo se manda una vez, así que al despertar hay que ponerlo todo de nuevo.

use hub_core::{Device, DeviceId, Lighting, ProfileStore};
use std::collections::BTreeSet;
use std::time::Duration;

const GPU: &str = "gpu-gigabyte-rgb";
/// Lo que tardan los aparatos en volver a contestar tras despertar.
const SETTLE: Duration = Duration::from_secs(4);
/// Cada cuánto se repasa el color de la gráfica: también lo pierde si se reinicia su controlador.
const EVERY: Duration = Duration::from_secs(60);

/// ¿Avisa Windows de que el PC acaba de despertar?
pub fn is_wake(msg: u32, wp: usize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{PBT_APMRESUMEAUTOMATIC, WM_POWERBROADCAST};
    msg == WM_POWERBROADCAST && wp == PBT_APMRESUMEAUTOMATIC as usize
}

/// Vuelve a poner el perfil entero, sin parar a quien avisa.
pub fn woke(dry_run: bool) {
    std::thread::spawn(move || {
        std::thread::sleep(SETTLE);
        crate::log("el PC ha despertado: se ponen otra vez las luces");
        crate::apply_serial(dry_run);
    });
}

/// La luz de la gráfica si es de las que se mandan una sola vez. Las animadas ya se mandan sin parar
/// (y, con Nexo cerrado, repetirlas las haría empezar de nuevo).
fn steady(store: &ProfileStore, enabled: &BTreeSet<String>) -> Option<Lighting> {
    let l = store.lighting_for(&DeviceId(GPU.into()))?;
    (hub_core::config::allowed(enabled, GPU) && hub_core::anim::frame(&l, 0.0).is_none()).then_some(l)
}

/// Pone la luz; si el aparato falla (su controlador se ha reiniciado) lo busca otra vez, una sola.
fn repaint<D: Device>(device: &mut Option<D>, l: &Lighting, mut find: impl FnMut() -> Option<D>) -> bool {
    for _ in 0..2 {
        if device.is_none() {
            *device = find();
        }
        match device.as_mut().map(|d| d.set_lighting(l)) {
            Some(Ok(())) => return true,
            Some(Err(hub_core::DeviceError::OfficialAppRunning(_))) | None => return false,
            Some(Err(_)) => *device = None,
        }
    }
    false
}

pub fn watch(dry_run: bool) {
    std::thread::spawn(move || {
        let dir = hub_devices::transport::data_dir();
        let mut gpu = None;
        loop {
            std::thread::sleep(EVERY);
            // Con el candado cogido se lee lo elegido: así no se pone un color que se acaba de cambiar.
            let _g = hub_devices::lock::hardware();
            if let Some(l) = steady(&ProfileStore::load(&dir), &hub_core::AppConfig::load(&dir).enabled) {
                repaint(&mut gpu, &l, || hub_devices::gigabyte_gpu::detect_gigabyte_gpu(dry_run));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::{DeviceError, DeviceStatus, Effect, Rgb};

    struct Fake {
        broken: bool,
        got: Vec<Lighting>,
    }
    impl Device for Fake {
        fn id(&self) -> DeviceId {
            DeviceId(GPU.into())
        }
        fn name(&self) -> String {
            GPU.into()
        }
        fn status(&self) -> DeviceStatus {
            DeviceStatus::Ok
        }
        fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
            if self.broken {
                return Err(DeviceError::Io("reiniciado".into()));
            }
            self.got.push(*l);
            Ok(())
        }
    }

    fn store(effect: Effect) -> (ProfileStore, Lighting) {
        let l = Lighting { effect, color: Rgb::new(0xEF, 0x54, 0), brightness: 80 };
        let mut s = ProfileStore::default();
        s.profiles[0].lighting.clear();
        s.profiles[0].lighting.insert("*".into(), l);
        (s, l)
    }

    #[test]
    fn only_the_wake_notice_counts() {
        // 0x218 = aviso de energía; 0x12 = ha despertado, 0x4 = se va a dormir, 0x7 = además hay alguien delante.
        assert!(is_wake(0x218, 0x12));
        assert!(!is_wake(0x218, 0x4) && !is_wake(0x218, 0x7) && !is_wake(0x113, 0x12));
    }

    #[test]
    fn repeats_steady_lights_but_never_animated_ones() {
        let on: BTreeSet<String> = [GPU.to_string()].into();
        let (s, l) = store(Effect::Static);
        assert_eq!(steady(&s, &on), Some(l));
        assert!(steady(&store(Effect::Off).0, &on).is_some(), "apagadas también: si no, se encenderían solas");
        assert_eq!(steady(&store(Effect::Breathing).0, &on), None);
        assert_eq!(steady(&store(Effect::ColorCycle).0, &on), None);
    }

    #[test]
    fn a_restarted_card_is_found_again_once() {
        let (_, l) = store(Effect::Static);
        let mut d = Some(Fake { broken: true, got: vec![] });
        let mut looked = 0;
        assert!(repaint(&mut d, &l, || { looked += 1; Some(Fake { broken: false, got: vec![] }) }));
        assert_eq!((looked, d.as_ref().unwrap().got.as_slice()), (1, &[l][..]));
        assert!(repaint(&mut d, &l, || panic!("ya la tiene")));
        let (mut none, mut looked) = (None::<Fake>, 0);
        assert!(!repaint(&mut none, &l, || { looked += 1; None }));
        assert_eq!(looked, 1);
    }
}
