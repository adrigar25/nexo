//! La bomba y los ventiladores siguen la temperatura también con Nexo cerrado.
//!
//! Con la ventana de Nexo abierta (o escondida) lo lleva ella; si no, este hilo. Nunca los dos.

use hub_core::{Device, ProfileStore, SettingValue};
use hub_devices::lianli::{LianLiGalahad2, COOLING, CURVE};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(1);
/// Si la refrigeración no aparece, cada cuánto se busca otra vez.
const LOOK_AGAIN: Duration = Duration::from_secs(30);
const ID: &str = "lianli-galahad2";

/// Lo elegido en el perfil activo: (curva, modo).
type Choice = (Option<SettingValue>, Option<SettingValue>);

static RUNNING: AtomicBool = AtomicBool::new(false);
static KEEPER: Mutex<Option<Keeper<LianLiGalahad2>>> = Mutex::new(None);

pub fn choice(store: &ProfileStore) -> Choice {
    let s = store.active_profile().and_then(|p| p.settings.get(ID));
    let get = |k| s.and_then(|s| s.get(k)).cloned();
    (get(CURVE), get(COOLING))
}

/// El perfil sin la velocidad: quien la lleva es la ventana o este hilo, no quien pone las luces.
pub fn without_speed(mut store: ProfileStore) -> ProfileStore {
    for s in store.profiles.iter_mut().filter_map(|p| p.settings.get_mut(ID)) {
        s.remove(CURVE);
        s.remove(COOLING);
    }
    store
}

/// ¿Lleva alguien la velocidad aparte de quien pone el perfil?
pub fn someone_keeps_it() -> bool {
    RUNNING.load(Ordering::SeqCst) || hub_system::system::window_running()
}

struct Keeper<D> {
    device: Option<D>,
    applied: Choice,
    looked: Option<Instant>,
}

impl<D: Device> Keeper<D> {
    fn new() -> Keeper<D> {
        Keeper { device: None, applied: (None, None), looked: None }
    }

    /// Un paso. Con la ventana abierta suelta el aparato (`let_go`) sin tocar la velocidad.
    fn tick(&mut self, window: bool, want: Choice, now: Instant, find: impl FnOnce() -> Option<D>, let_go: impl FnOnce(D)) {
        if window || want.1.is_none() {
            if let Some(d) = self.device.take() {
                let_go(d);
            }
            (self.applied, self.looked) = ((None, None), None);
            return;
        }
        if self.device.is_none() {
            if self.looked.is_some_and(|l| now.saturating_duration_since(l) < LOOK_AGAIN) {
                return;
            }
            self.looked = Some(now);
            self.applied = (None, None);
            self.device = find();
        }
        let Some(d) = self.device.as_mut() else { return };
        if self.applied != want {
            // Una curva estropeada no impide poner el modo.
            if let Some(c) = &want.0 {
                let _ = d.apply_setting(CURVE, c);
            }
            // Si L-Connect está abierto o falla, se intenta otra vez en el siguiente paso.
            if want.1.as_ref().is_some_and(|m| d.apply_setting(COOLING, m).is_ok()) {
                self.applied = want;
            }
        }
        d.sensors();
        if d.status() == hub_core::DeviceStatus::Disconnected {
            self.device = None;
        }
    }
}

pub fn watch(dry_run: bool) {
    RUNNING.store(true, Ordering::SeqCst);
    *KEEPER.lock().unwrap() = Some(Keeper::new());
    std::thread::spawn(move || {
        let dir = hub_devices::transport::data_dir();
        loop {
            let want = choice(&ProfileStore::load(&dir));
            {
                // Con el candado cogido se vuelve a mirar si está la ventana: así no se pisan.
                let _g = hub_devices::lock::hardware();
                let mut k = KEEPER.lock().unwrap();
                let Some(k) = k.as_mut() else { return };
                let find = || hub_devices::lianli::detect_lianli(&hub_devices::transport::enumerate_hid(), dry_run);
                k.tick(hub_system::system::window_running(), want, Instant::now(), find, LianLiGalahad2::hand_over);
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// Al salir: suelta el aparato, que no se queda en silencio sin nadie mirando.
pub fn stop() {
    let _g = hub_devices::lock::hardware();
    drop(KEEPER.lock().unwrap_or_else(|e| e.into_inner()).take());
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::{DeviceError, DeviceId, DeviceStatus, Sensor};
    use std::sync::Arc;

    #[derive(Clone)]
    struct Fake(Arc<Mutex<Vec<String>>>, DeviceStatus);
    impl Device for Fake {
        fn id(&self) -> DeviceId {
            DeviceId(ID.into())
        }
        fn name(&self) -> String {
            ID.into()
        }
        fn status(&self) -> DeviceStatus {
            self.1
        }
        fn sensors(&mut self) -> Vec<Sensor> {
            vec![]
        }
        fn apply_setting(&mut self, key: &str, _: &SettingValue) -> Result<(), DeviceError> {
            self.0.lock().unwrap().push(key.into());
            Ok(())
        }
    }

    fn v(s: &str) -> Option<SettingValue> {
        Some(SettingValue::Choice(s.into()))
    }

    #[test]
    fn works_only_while_the_window_is_closed() {
        let log = Arc::new(Mutex::new(vec![]));
        let fake = Fake(log.clone(), DeviceStatus::Ok);
        let mut k = Keeper::new();
        let now = Instant::now();
        let want = (v("curva"), v("Personalizado"));
        k.tick(true, want.clone(), now, || panic!("con la ventana abierta no se toca"), |_: Fake| ());
        k.tick(false, want.clone(), now, || Some(fake.clone()), |_| ());
        k.tick(false, want.clone(), now, || panic!("ya lo tiene"), |_| ());
        assert_eq!(*log.lock().unwrap(), [CURVE, COOLING], "la curva primero, y una sola vez");
        let mut freed = false;
        k.tick(true, want.clone(), now, || None, |_| freed = true);
        assert!(freed && k.device.is_none());
        k.tick(false, want, now, || Some(fake), |_| ());
        assert_eq!(log.lock().unwrap().len(), 4, "al cerrarse la ventana vuelve a empezar");
    }

    #[test]
    fn a_missing_cooler_is_looked_for_now_and_then() {
        let mut k: Keeper<Fake> = Keeper::new();
        let now = Instant::now();
        let mut n = 0;
        for s in 0..60 {
            k.tick(false, (None, v("Automático")), now + Duration::from_secs(s), || { n += 1; None }, |_| ());
        }
        assert_eq!(n, 2);
        k.tick(false, (None, None), now + Duration::from_secs(99), || panic!("sin nada elegido no se toca"), |_| ());
    }

    #[test]
    fn lights_do_not_carry_the_speed() {
        let mut s = ProfileStore::default();
        let set = s.profiles[0].settings.entry(ID.into()).or_default();
        set.insert(COOLING.into(), v("Automático").unwrap());
        set.insert("otro".into(), v("x").unwrap());
        assert_eq!(choice(&s), (None, v("Automático")));
        let s = without_speed(s);
        assert_eq!(choice(&s), (None, None));
        assert_eq!(s.profiles[0].settings[ID].len(), 1);
    }
}
