//! Hilo del hardware: detecta, aplica y lee sensores. La ventana solo manda órdenes
//! y recibe fotos del estado, así nunca se congela.

use eframe::egui;
use hub_core::fade::Fader;
use hub_core::{Device, DeviceId, DeviceStatus, Effect, Lighting, OfficialApp, ProfileStore, Sensor, Setting, SettingValue};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Foto de un aparato para dibujarlo.
#[derive(Clone)]
pub struct Snap {
    pub id: DeviceId,
    pub name: String,
    pub status: DeviceStatus,
    pub sensors: Vec<Sensor>,
    pub effects: &'static [Effect],
    /// Sitio en la ola (0–1).
    pub place: f32,
    pub settings: Vec<Setting>,
    pub official: Option<&'static OfficialApp>,
}

pub enum Cmd {
    Light(Vec<(DeviceId, Lighting)>),
    Setting(DeviceId, String, SettingValue),
    Profile(Box<ProfileStore>),
    /// Turno de cada aparato o salida (`aparato/salida`) en los efectos que viajan.
    /// Turno de cada pieza y qué salida es la barra de la gráfica.
    Places(BTreeMap<String, f32>, Option<&'static str>),
    /// Prueba de conectores: esos aparatos se quedan con esas luces; vacío = vuelven a la suya.
    Test(Vec<(DeviceId, Vec<Lighting>)>),
    /// Aparatos activados por el usuario (ver `hub_core::config::OPT_IN`).
    Enabled(BTreeSet<String>),
    /// Entre qué niveles respira.
    Anim(hub_core::anim::Tuning),
    /// El punto álgido de ese efecto fue en ese momento.
    Align(Effect, Instant),
}

pub enum Msg {
    Devices(Vec<Snap>),
    Error(String),
}

const SENSORS_EVERY: Duration = Duration::from_secs(1);
const SETTINGS_EVERY: Duration = Duration::from_secs(10);

/// El efecto pedido si el aparato lo tiene; si no, fijo (o el primero que tenga).
pub fn effect_for(effects: &[Effect], wanted: Effect) -> Option<Effect> {
    if effects.is_empty() {
        None
    } else if effects.contains(&wanted) {
        Some(wanted)
    } else if effects.contains(&wanted.native()) {
        Some(wanted.native())
    } else if effects.contains(&Effect::Static) {
        Some(Effect::Static)
    } else {
        Some(effects[0])
    }
}

/// Cada cuánto se manda un fotograma de las animaciones comunes.
const FRAME_EVERY: Duration = Duration::from_millis(16);

/// Lo que hay que saber de los aparatos para animarlos.
#[derive(Default)]
pub struct Layout {
    pub fast: Vec<DeviceId>,
    pub zones: BTreeMap<DeviceId, &'static [&'static str]>,
    pub places: BTreeMap<String, f32>,
    /// Salida (`aparato/salida`) que la luz puede recorrer de punta a punta.
    pub bar: Option<&'static str>,
}

impl Layout {
    /// Turno de cada salida del aparato (uno solo si no tiene); `None` si no lo anima Nexo.
    fn turns(&self, id: &DeviceId) -> Option<Vec<f32>> {
        let own = self.places.get(id.as_str()).copied().unwrap_or(self.fast.iter().position(|f| f == id)? as f32 / self.fast.len() as f32);
        Some(match self.zones.get(id) {
            Some(z) => z.iter().map(|z| self.places.get(&format!("{id}/{z}", id = id.as_str())).copied().unwrap_or(own)).collect(),
            None => vec![own],
        })
    }

    /// Qué salida del aparato es la barra.
    fn bar_zone(&self, id: &DeviceId) -> Option<usize> {
        let z = self.bar?.strip_prefix(id.as_str())?.strip_prefix('/')?;
        self.zones.get(id)?.iter().position(|n| *n == z)
    }

    /// Nombre con el que se sigue el cambio suave de cada salida.
    fn keys(&self, id: &DeviceId) -> Vec<DeviceId> {
        match self.zones.get(id) {
            Some(z) => z.iter().map(|z| DeviceId(format!("{}/{z}", id.as_str()))).collect(),
            None => vec![id.clone()],
        }
    }

    fn place(&self, id: &DeviceId) -> f32 {
        self.turns(id).and_then(|t| t.last().copied()).unwrap_or(0.0)
    }
}

/// Efecto y turno de la barra si la luz la puede recorrer ahora: mientras cruza no se le puede mandar
/// nada a la placa, así que lo demás que cuelga de ella tiene que estar quieto o ir en el mismo efecto.
pub fn bar_turn(bar: Option<&str>, places: &BTreeMap<String, f32>, light: impl Fn(&str) -> Option<Lighting>) -> Option<(Effect, f32)> {
    let bar = bar?;
    let dev = bar.split('/').next()?;
    let e = light(bar)?.effect;
    let free = |k: &str| light(k).is_none_or(|l| l.effect == e || hub_core::anim::frame(&l, 0.0).is_none());
    let mut others = places.keys().filter(|k| k.split('/').next() == Some(dev) && *k != dev);
    (hub_core::anim::crosses(e) && others.all(|k| free(k)) && free(&format!("{dev}/board"))).then(|| places.get(bar).map(|p| (e, *p))).flatten()
}

/// El cambio suave, llevado salida a salida, y si la luz está cruzando la barra.
#[derive(Default)]
struct Fades(Fader, bool);

impl Fades {
    fn sent(&mut self, lay: &Layout, id: &DeviceId, l: &[Lighting]) {
        for (i, k) in lay.keys(id).iter().enumerate() {
            if let Some(l) = l.get(i).or(l.last()) {
                self.0.sent(k, l);
            }
        }
    }
    /// Empieza el cambio suave de las salidas cuya luz es distinta en `old` y `new`.
    fn begin(&mut self, lay: &Layout, id: &DeviceId, now: f64, old: Option<&[Lighting]>, new: &[Lighting]) -> bool {
        lay.keys(id).iter().enumerate().fold(false, |any, (i, k)| (old.is_none_or(|o| o.get(i) != new.get(i)) && self.0.begin(k, now)) | any)
    }
    fn fading(&self, lay: &Layout, id: &DeviceId) -> bool {
        lay.keys(id).iter().any(|k| self.0.fading(k))
    }
}

/// Luz de cada salida de un aparato (una sola si no tiene).
type Wanted = Vec<(DeviceId, Vec<Lighting>)>;

/// Junta lo pedido por aparato: cada orden va a una salida (`aparato/salida`) o al aparato entero.
fn merge(list: Vec<(DeviceId, Lighting)>, wanted: &Wanted, lay: &Layout) -> Wanted {
    let mut out: Wanted = vec![];
    for (key, l) in list {
        let id = DeviceId(key.as_str().split('/').next().unwrap_or_default().into());
        let keys = lay.keys(&id);
        let i = out.iter().position(|(o, _)| *o == id).unwrap_or_else(|| {
            let now = wanted.iter().find(|(w, _)| *w == id).map_or(vec![l; keys.len()], |w| w.1.clone());
            out.push((id.clone(), now));
            out.len() - 1
        });
        for (_, slot) in keys.iter().zip(out[i].1.iter_mut()).filter(|(k, _)| key == id || **k == key) {
            *slot = l;
        }
    }
    out
}

/// Manda la luz: una para todo el aparato o, si cambian entre sí, una por salida.
fn put(d: &mut dyn Device, l: &[Lighting]) -> Result<(), hub_core::DeviceError> {
    match l {
        [] => Ok(()),
        [first, rest @ ..] if rest.iter().all(|x| x == first) => d.set_lighting(first),
        _ => d.set_zones(l),
    }
}

/// Manda a cada aparato que se anima o está cambiando su color de este instante. `false` si no había ninguno.
fn send_frame(devices: &mut [Box<dyn Device>], wanted: &[(DeviceId, Vec<Lighting>)], lay: &Layout, enabled: &BTreeSet<String>, player: &hub_core::anim::Player, fader: &mut Fades, now: f64) -> bool {
    let mut any = false;
    for (id, l) in lights_now(wanted, lay, player, fader, now) {
        if !hub_core::config::allowed(enabled, id.as_str()) {
            continue;
        }
        if let Some(d) = devices.iter_mut().find(|d| d.id() == id) {
            let bar = lay.bar_zone(&id).and_then(|z| Some((z, *wanted.iter().find(|w| w.0 == id)?.1.get(z)?, *lay.turns(&id)?.get(z)?)));
            if let Some((z, want, turn)) = bar {
                let k = player.sweep(&want, turn).filter(|_| !fader.fading(lay, &id));
                // Si se llega tarde se deja para la vuelta siguiente: se cortaría a medias.
                if let Some((_, color)) = k.filter(|k| !fader.1 && k.0 < 0.1) {
                    let mut go = l.clone();
                    go[z] = Lighting { effect: Effect::Static, color, ..want };
                    fader.1 = d.sweep(z, &go).is_ok();
                }
                fader.1 &= k.is_some();
                if fader.1 {
                    any = true;
                    continue;
                }
            }
            // Un fallo aquí ya se ve en el estado de la tarjeta; no se avisa 30 veces por segundo.
            let _ = put(d.as_mut(), &l);
            fader.sent(lay, &id, &l);
            any = true;
        }
    }
    any
}

/// Los fotogramas de las animaciones y, encima, los cambios suaves que haya en marcha.
fn lights_now(wanted: &[(DeviceId, Vec<Lighting>)], lay: &Layout, player: &hub_core::anim::Player, fader: &mut Fades, now: f64) -> Vec<(DeviceId, Vec<Lighting>)> {
    let mut out = frames(wanted, lay, player);
    out.extend(wanted.iter().filter(|(id, l)| fader.fading(lay, id) && l.iter().all(|l| hub_core::anim::frame(l, 0.0).is_none())).cloned());
    for (id, l) in out.iter_mut() {
        for (k, l) in lay.keys(id).iter().zip(l) {
            *l = fader.0.step(k, *l, now, player.tuning.fade_ms);
        }
    }
    out
}

/// Los que no están en la prueba de conectores: esos no se tocan hasta que acabe.
fn live(wanted: &[(DeviceId, Vec<Lighting>)], testing: &[DeviceId]) -> Wanted {
    wanted.iter().filter(|(id, _)| !testing.contains(id)).cloned().collect()
}

/// ¿Hay que volver a leer los aparatos tras esta orden? Un cambio de luz o de respiración no lo
/// necesita, y leerlos para la animación: al arrastrar una barra llegan decenas seguidas.
fn needs_refresh(cmd: &Cmd) -> bool {
    !matches!(cmd, Cmd::Light(_) | Cmd::Anim(_) | Cmd::Align(..) | Cmd::Places(..))
}

/// Fotograma de este instante para los aparatos que Nexo anima él: todos salen del mismo reloj.
pub fn frames(wanted: &[(DeviceId, Vec<Lighting>)], lay: &Layout, player: &hub_core::anim::Player) -> Vec<(DeviceId, Vec<Lighting>)> {
    wanted
        .iter()
        .filter_map(|(id, l)| {
            let now: Vec<Option<Lighting>> = lay.turns(id)?.into_iter().zip(l).map(|(p, l)| player.frame(l, p)).collect();
            // Con una sola salida animada van todas: las quietas, con su color.
            now.iter().any(Option::is_some).then(|| (id.clone(), now.iter().zip(l).map(|(f, l)| f.unwrap_or(*l)).collect()))
        })
        .collect()
}

pub fn spawn(dry_run: bool, store: ProfileStore, enabled: BTreeSet<String>, tuning: hub_core::anim::Tuning, places: BTreeMap<String, f32>, bar: Option<&'static str>, ctx: egui::Context) -> (Sender<Cmd>, Receiver<Msg>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let (msg_tx, msg_rx) = mpsc::channel::<Msg>();
    std::thread::Builder::new()
        .name("hardware".into())
        .spawn(move || run(dry_run, store, enabled, tuning, places, bar, ctx, cmd_rx, msg_tx))
        .expect("hilo del hardware");
    (cmd_tx, msg_rx)
}

fn run(dry_run: bool, store: ProfileStore, mut enabled: BTreeSet<String>, tuning: hub_core::anim::Tuning, places: BTreeMap<String, f32>, bar: Option<&'static str>, ctx: egui::Context, rx: Receiver<Cmd>, tx: Sender<Msg>) {
    // El candado se suelta antes de esperar órdenes: así el agente puede aplicar entre medias.
    let guard = hub_devices::lock::hardware();
    let mut devices = hub_devices::registry::detect_all(dry_run);
    let send_err = |tx: &Sender<Msg>, devices: &[Box<dyn Device>], id: &DeviceId, e: hub_core::DeviceError| {
        let name = devices.iter().find(|d| &d.id() == id).map(|d| d.name()).unwrap_or_default();
        let _ = tx.send(Msg::Error(format!("{name}: {e}")));
    };
    for (id, e) in hub_devices::registry::apply_profile(&mut devices, &store, &enabled) {
        if !matches!(e, hub_core::DeviceError::OfficialAppRunning(_)) {
            send_err(&tx, &devices, &id, e);
        }
    }
    let mut settings: Vec<Vec<Setting>> = devices.iter_mut().map(|d| d.settings()).collect();
    drop(guard);
    // Animaciones comunes: lo que se pidió para cada aparato y un único reloj para todos.
    let fast: Vec<DeviceId> = devices.iter().filter(|d| d.fast_lighting()).map(|d| d.id()).collect();
    let zones = devices.iter().filter(|d| !d.zones().is_empty()).map(|d| (d.id(), d.zones())).collect();
    let mut lay = Layout { fast: fast.clone(), zones, places, bar };
    let mut testing: Vec<DeviceId> = vec![];
    let from_store = |s: &ProfileStore, lay: &Layout, devices: &[Box<dyn Device>]| -> Wanted {
        devices.iter().filter_map(|d| Some((d.id(), lay.keys(&d.id()).iter().map(|k| s.lighting_for(k)).collect::<Option<_>>()?))).collect()
    };
    let mut wanted = from_store(&store, &lay, &devices);
    let clock = Instant::now();
    let own_fade: Vec<DeviceId> = devices.iter().filter(|d| d.own_fade()).map(|d| d.id()).collect();
    let smooth = |id: &DeviceId, enabled: &BTreeSet<String>| fast.contains(id) && !own_fade.contains(id) && hub_core::config::allowed(enabled, id.as_str());
    let mut fader = Fades::default();
    for (id, l) in &wanted {
        fader.sent(&lay, id, l);
    }
    let mut player = hub_core::anim::Player::new(tuning);
    let mut next_frame = Instant::now();
    let mut last_settings = Instant::now();
    let mut next = Instant::now();
    loop {
        player.bar = bar_turn(lay.bar, &lay.places, |k| {
            let (id, _) = k.split_once('/')?;
            let id = DeviceId(id.into());
            let i = lay.keys(&id).iter().position(|x| x.as_str() == k)?;
            wanted.iter().find(|w| w.0 == id)?.1.get(i).copied()
        });
        if Instant::now() >= next {
            let _g = hub_devices::lock::hardware();
            if last_settings.elapsed() >= SETTINGS_EVERY {
                settings = devices.iter_mut().map(|d| d.settings()).collect();
                last_settings = Instant::now();
            }
            // Los sensores se leen aparato a aparato, colando fotogramas entre medias
            // para que una lectura lenta no deje la animación parada.
            let mut sensors = Vec::with_capacity(devices.len());
            for i in 0..devices.len() {
                sensors.push(devices[i].sensors());
                if Instant::now() >= next_frame {
                    player.advance(clock.elapsed().as_secs_f64());
                    if send_frame(&mut devices, &live(&wanted, &testing), &lay, &enabled, &player, &mut fader, clock.elapsed().as_secs_f64()) {
                        next_frame = Instant::now() + FRAME_EVERY;
                    }
                }
            }
            let snaps = devices
                .iter_mut()
                .zip(&settings)
                .zip(sensors)
                .map(|((d, s), sensors)| Snap {
                    id: d.id(),
                    name: d.name(),
                    sensors,
                    status: d.status(),
                    effects: if d.fast_lighting() { Effect::ALL } else { d.lighting_effects() },
                    place: lay.place(&d.id()),
                    settings: s.clone(),
                    official: d.official_app(),
                })
                .collect();
            if tx.send(Msg::Devices(snaps)).is_err() {
                return; // La ventana se cerró.
            }
            ctx.request_repaint();
            next = Instant::now() + SENSORS_EVERY;
        }
        let mut animating = fader.0.active() || !frames(&live(&wanted, &testing), &lay, &player).is_empty();
        if animating && Instant::now() >= next_frame {
            let start = Instant::now();
            let _g = hub_devices::lock::hardware();
            player.advance(clock.elapsed().as_secs_f64());
            animating = send_frame(&mut devices, &live(&wanted, &testing), &lay, &enabled, &player, &mut fader, clock.elapsed().as_secs_f64());
            next_frame = start + FRAME_EVERY;
        }
        let wake = if animating { next.min(next_frame) } else { next };
        let cmd = match rx.recv_timeout(wake.saturating_duration_since(Instant::now())) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // Un cambio de luz no necesita foto nueva (la ventana ya lo pinta); el resto sí.
        let refresh = needs_refresh(&cmd);
        let g = hub_devices::lock::hardware();
        match cmd {
            Cmd::Light(list) => {
                for (id, mut l) in merge(list, &wanted, &lay) {
                    if !hub_core::config::allowed(&enabled, id.as_str()) {
                        continue;
                    }
                    let Some(d) = devices.iter_mut().find(|d| d.id() == id) else { continue };
                    let old = wanted.iter().find(|(i, _)| *i == id).map(|w| w.1.clone());
                    let same = old.as_ref() == Some(&l);
                    wanted.retain(|(i, _)| *i != id);
                    wanted.push((id.clone(), l.clone()));
                    if testing.contains(&id) {
                        continue; // Se verá al acabar la prueba.
                    }
                    if smooth(&id, &enabled) && player.tuning.fade_ms > 0 && (fader.fading(&lay, &id) && same || !same && fader.begin(&lay, &id, clock.elapsed().as_secs_f64(), old.as_deref(), &l)) {
                        continue; // Cambia poco a poco en los siguientes fotogramas.
                    }
                    if d.fast_lighting() && l.iter().any(|l| hub_core::anim::frame(l, 0.0).is_some()) {
                        continue; // Lo anima Nexo en el siguiente fotograma.
                    }
                    if d.lighting_effects().is_empty() {
                        continue;
                    }
                    for l in l.iter_mut() {
                        l.effect = effect_for(d.lighting_effects(), l.effect).unwrap_or(l.effect);
                    }
                    fader.sent(&lay, &id, &l);
                    // Con la app oficial abierta el aviso ya se ve en la tarjeta.
                    if let Err(e) = put(d.as_mut(), &l) {
                        if matches!(e, hub_core::DeviceError::OfficialAppRunning(_)) {
                            continue;
                        }
                        send_err(&tx, &devices, &id, e);
                    }
                }
            }
            Cmd::Setting(id, key, v) => {
                if let Some(i) = devices.iter().position(|d| d.id() == id) {
                    match devices[i].apply_setting(&key, &v) {
                        Ok(()) => settings[i] = devices[i].settings(),
                        Err(e) => send_err(&tx, &devices, &id, e),
                    }
                }
            }
            Cmd::Places(p, b) => (lay.places, lay.bar) = (p, b),
            Cmd::Test(list) => {
                fader.1 = false;
                // Al acabar, cada uno vuelve a su luz poco a poco desde el color de la prueba.
                for id in std::mem::take(&mut testing) {
                    fader.begin(&lay, &id, clock.elapsed().as_secs_f64(), None, &[]);
                }
                for (id, l) in list {
                    let Some(d) = devices.iter_mut().find(|d| d.id() == id).filter(|_| fast.contains(&id) && hub_core::config::allowed(&enabled, id.as_str())) else { continue };
                    let r = put(d.as_mut(), &l);
                    fader.sent(&lay, &id, &l);
                    testing.push(id.clone());
                    if let Err(e) = r {
                        send_err(&tx, &devices, &id, e);
                    }
                }
            }
            Cmd::Anim(t) => player.tuning = t,
            Cmd::Align(e, at) => player.align(e, at.elapsed().as_secs_f64()),
            Cmd::Enabled(e) => {
                enabled = e;
                fader.0.keep(|id| hub_core::config::allowed(&enabled, id.as_str().split('/').next().unwrap_or_default()));
                for d in devices.iter_mut().filter(|d| !hub_core::config::allowed(&enabled, d.id().as_str())) {
                    d.discard_pending();
                }
            }
            Cmd::Profile(store) => {
                let old = std::mem::replace(&mut wanted, from_store(&store, &lay, &devices));
                let now = clock.elapsed().as_secs_f64();
                let mut fading = vec![];
                for (id, l) in &wanted {
                    if testing.contains(id) {
                        fading.push(id.clone());
                        continue;
                    }
                    let before = old.iter().find(|(o, _)| o == id).map(|o| o.1.as_slice());
                    let changed = before != Some(l.as_slice());
                    if smooth(id, &enabled) && player.tuning.fade_ms > 0 && (fader.fading(&lay, id) && !changed || changed && fader.begin(&lay, id, now, before, l)) {
                        fading.push(id.clone());
                    } else {
                        fader.sent(&lay, id, l);
                    }
                }
                for (id, e) in hub_devices::registry::apply_profile_fading(&mut devices, &store, &enabled, &fading) {
                    if !matches!(e, hub_core::DeviceError::OfficialAppRunning(_)) {
                        send_err(&tx, &devices, &id, e);
                    }
                }
                settings = devices.iter_mut().map(|d| d.settings()).collect();
            }
        }
        drop(g);
        if refresh {
            next = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_a_light_or_breathing_bar_does_not_stall_the_animation() {
        assert!(!needs_refresh(&Cmd::Light(vec![])));
        assert!(!needs_refresh(&Cmd::Anim(Default::default())), "cada paso de la barra paraba la animación para leer sensores");
        assert!(needs_refresh(&Cmd::Enabled(Default::default())));
        assert!(needs_refresh(&Cmd::Setting(DeviceId("x".into()), "k".into(), SettingValue::Int(1))));
    }

    #[test]
    fn animations_run_at_sixty_frames_a_second() {
        assert!(FRAME_EVERY <= Duration::from_millis(17));
    }

    #[test]
    fn animated_devices_share_one_clock() {
        let id = |s: &str| DeviceId(s.into());
        let breathe = |r| Lighting { effect: Effect::Breathing, color: hub_core::Rgb::new(r, 0, 0), brightness: 100 };
        let fixed = Lighting { effect: Effect::Static, color: hub_core::Rgb::new(9, 9, 9), brightness: 100 };
        let wanted = [(id("placa"), vec![breathe(200)]), (id("grafica"), vec![breathe(200)]), (id("teclado"), vec![breathe(200)]), (id("mando"), vec![fixed])];
        let lay = Layout { fast: vec![id("placa"), id("grafica"), id("mando")], ..Default::default() };
        let mut player = hub_core::anim::Player::default();
        let f = frames(&wanted, &lay, &player);
        assert_eq!(f.iter().map(|(i, _)| i.0.as_str()).collect::<Vec<_>>(), ["placa", "grafica"], "ni el lento ni el fijo");
        assert_eq!(f[0].1, f[1].1, "mismo color en el mismo instante");
        assert_eq!(f[0].1[0].effect, Effect::Static);
        for i in 0..60 {
            player.advance(i as f64 / 60.0);
        }
        assert_ne!(f[0].1, frames(&wanted, &lay, &player)[0].1, "y cambia con el tiempo");
    }

    #[test]
    fn a_change_is_gradual_and_then_stops_sending() {
        let id = DeviceId("placa".into());
        let at = |c| Lighting { effect: Effect::Static, color: c, brightness: 100 };
        let (a, b) = (at(hub_core::Rgb::new(200, 0, 0)), at(hub_core::Rgb::new(0, 0, 200)));
        let wanted = [(id.clone(), vec![b])];
        let lay = Layout { fast: vec![id.clone()], ..Default::default() };
        let player = hub_core::anim::Player::new(hub_core::anim::Tuning { fade_ms: 1000, ..Default::default() });
        let mut fader = Fades::default();
        fader.sent(&lay, &id, &[a]);
        assert!(fader.begin(&lay, &id, 0.0, Some(&[a]), &[b]));
        let mid = lights_now(&wanted, &lay, &player, &mut fader, 0.3)[0].1[0].color;
        assert!(mid.r > 50 && mid.b > 50, "{mid:?}");
        assert_eq!(lights_now(&wanted, &lay, &player, &mut fader, 1.1), [(id.clone(), vec![b])], "acaba en el color elegido");
        assert!(lights_now(&wanted, &lay, &player, &mut fader, 1.2).is_empty(), "y ya no manda más");
    }

    #[test]
    fn a_wave_reaches_each_output_in_its_turn_and_a_still_light_is_one() {
        let (id, other) = (DeviceId("placa".into()), DeviceId("ram".into()));
        let lay = Layout {
            fast: vec![id.clone(), other.clone()],
            zones: [(id.clone(), &["a", "b"][..])].into(),
            places: [("placa/a".to_string(), 0.75), ("placa/b".to_string(), 0.25), ("ram".to_string(), 0.5)].into(),
            bar: None,
        };
        let l = |effect| Lighting { effect, color: hub_core::Rgb::new(200, 0, 0), brightness: 100 };
        let mut player = hub_core::anim::Player::default();
        // En qué fotograma se enciende cada una: primero la de turno más bajo.
        let mut seen = [None; 3];
        for i in 0..240 {
            player.advance(i as f64 / 60.0);
            let f = frames(&[(id.clone(), vec![l(Effect::Chase); 2]), (other.clone(), vec![l(Effect::Chase)])], &lay, &player);
            for (s, c) in seen.iter_mut().zip([f[0].1[1], f[1].1[0], f[0].1[0]]) {
                if c.color.r > 190 {
                    s.get_or_insert(i);
                }
            }
        }
        let [b, ram, a] = seen.map(Option::unwrap);
        assert!(b < ram && ram < a, "{b} {ram} {a}");
        let still = frames(&[(id.clone(), vec![l(Effect::Breathing); 2])], &lay, &player);
        assert_eq!(still[0].1[0], still[0].1[1], "lo que no viaja va a la vez");
        assert!(live(&[(id.clone(), vec![l(Effect::Wave); 2])], &[id.clone()]).is_empty(), "en la prueba no se anima");
    }

    /// Apunta lo que recibe la placa: fotogramas y pasadas de la barra.
    struct Board(std::sync::Arc<std::sync::Mutex<Vec<bool>>>);
    impl Device for Board {
        fn id(&self) -> DeviceId {
            DeviceId("msi-mystic-7c56".into())
        }
        fn name(&self) -> String {
            "placa".into()
        }
        fn status(&self) -> DeviceStatus {
            DeviceStatus::Ok
        }
        fn set_lighting(&mut self, _: &Lighting) -> Result<(), hub_core::DeviceError> {
            self.0.lock().unwrap().push(false);
            Ok(())
        }
        fn set_zones(&mut self, _: &[Lighting]) -> Result<(), hub_core::DeviceError> {
            self.0.lock().unwrap().push(false);
            Ok(())
        }
        fn sweep(&mut self, zone: usize, l: &[Lighting]) -> Result<(), hub_core::DeviceError> {
            let dark = hub_core::Rgb::new(0, 0, 0);
            assert!(zone == 1 && l[1].effect == Effect::Static && l[1].color != dark);
            assert!(l[2].color == dark || l[2].color == l[1].color, "los delanteros, a oscuras o ya del color que cruza: {l:?}");
            self.0.lock().unwrap().push(true);
            Ok(())
        }
    }

    #[test]
    fn nothing_is_sent_to_the_board_while_the_light_crosses_the_bar() {
        let id = DeviceId("msi-mystic-7c56".into());
        let zones: &[&str] = &["jrgb1", "jrainbow1", "jrainbow2", "board"];
        let cfg = hub_core::config::AppConfig { tower: crate::tower::Wiring { answers: [Some(2), Some(2), Some(4), Some(1)], focus: None }.map(), ..Default::default() };
        let lay = Layout { fast: vec![id.clone()], zones: [(id.clone(), zones)].into(), places: crate::tower::places(&cfg), bar: crate::tower::bar(&cfg) };
        let chase = Lighting { effect: Effect::Chase, color: hub_core::Rgb::new(0, 200, 0), brightness: 100 };
        let turn = |l: [Lighting; 4]| bar_turn(lay.bar, &lay.places, |k| zones.iter().position(|z| k.ends_with(&format!("/{z}"))).map(|i| l[i]));
        let neon = Lighting { effect: Effect::Neon, ..chase };
        let still = Lighting { effect: Effect::Static, ..chase };
        assert!(turn([neon, chase, still, chase]).is_some(), "JRGB1 no alimenta nada");
        assert_eq!(turn([chase, chase, neon, chase]), None, "los delanteros se quedarían parados");
        assert_eq!(turn([chase, neon, chase, chase]), None);
        let on = BTreeSet::from([id.as_str().to_string()]);
        for (e, times) in [(Effect::Chase, 4..=5), (Effect::Neon, 5..=7), (Effect::Wave, 5..=7), (Effect::Ocean, 3..=5)] {
            let light = Lighting { effect: e, ..chase };
            let mut player = hub_core::anim::Player::default();
            player.bar = turn([light; 4]);
            let log = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
            let mut devices: Vec<Box<dyn Device>> = vec![Box::new(Board(log.clone()))];
            let mut fader = Fades::default();
            let (mut quiet, mut gaps) = (0, vec![]);
            for i in 0..60 * 30 {
                let now = i as f64 / 60.0;
                player.advance(now);
                let before = log.lock().unwrap().len();
                assert!(send_frame(&mut devices, &[(id.clone(), vec![light; 4])], &lay, &on, &player, &mut fader, now), "sigue animando");
                match log.lock().unwrap().get(before) {
                    None => quiet += 1,
                    Some(false) if quiet > 0 => gaps.push(std::mem::take(&mut quiet)),
                    _ => {}
                }
            }
            let sweeps = log.lock().unwrap().iter().filter(|s| **s).count();
            assert!(times.contains(&sweeps), "{e:?}: una por color o por vuelta: {sweeps}");
            assert!(gaps.len() >= 3 && gaps.iter().all(|g| (129..=133).contains(g)), "{e:?}: silencio hasta que cruza: {gaps:?}");
        }
    }

    #[test]
    fn each_output_keeps_its_own_light() {
        let (id, z) = (DeviceId("placa".into()), |s: &str| DeviceId(s.into()));
        let lay = Layout { fast: vec![id.clone()], zones: [(id.clone(), &["a", "b"][..])].into(), ..Default::default() };
        let l = |effect, r| Lighting { effect, color: hub_core::Rgb::new(r, 0, 0), brightness: 100 };
        let (red, dark) = (l(Effect::Static, 200), l(Effect::Static, 10));
        let wanted = vec![(id.clone(), vec![dark; 2])];
        assert_eq!(merge(vec![(z("placa/b"), red)], &wanted, &lay), [(id.clone(), vec![dark, red])], "la otra no cambia");
        assert_eq!(merge(vec![(id.clone(), red)], &wanted, &lay), [(id.clone(), vec![red, red])], "al aparato entero");
        assert_eq!(merge(vec![(z("placa/a"), red), (z("placa/b"), red)], &wanted, &lay).len(), 1, "un solo envío");
        // Una animada y la otra quieta van en el mismo fotograma.
        let f = frames(&[(id.clone(), vec![red, l(Effect::Breathing, 200)])], &lay, &hub_core::anim::Player::default());
        assert_eq!((f[0].1[0], f[0].1[1].effect), (red, Effect::Static));
        // Y solo se funde la que cambia.
        let mut fader = Fades::default();
        fader.sent(&lay, &id, &[dark, dark]);
        assert!(fader.begin(&lay, &id, 0.0, Some(&[dark, dark]), &[dark, red]));
        assert!(!fader.0.fading(&z("placa/a")) && fader.0.fading(&z("placa/b")));
    }

    #[test]
    fn effect_falls_back_to_static_then_first() {
        assert_eq!(effect_for(&[Effect::Static, Effect::Off], Effect::Breathing), Some(Effect::Static));
        assert_eq!(effect_for(&[Effect::Off], Effect::Breathing), Some(Effect::Off));
        assert_eq!(effect_for(&[Effect::Static, Effect::Breathing], Effect::Breathing), Some(Effect::Breathing));
        assert_eq!(effect_for(&[], Effect::Static), None);
        assert_eq!(effect_for(&[Effect::Static, Effect::Breathing], Effect::Candle), Some(Effect::Breathing), "el más parecido que tenga");
    }
}
