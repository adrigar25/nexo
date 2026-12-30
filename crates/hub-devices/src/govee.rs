//! Tira LED Govee por la red de casa («LAN Control», que se activa en la app Govee Home).
//!
//! Un hilo aparte la busca, le manda solo el último color pedido y comprueba que ha llegado: por
//! Wi-Fi se pierden órdenes sueltas. Nunca frena a los demás aparatos.

use crate::ram::{set_white, white_settings};
use hub_core::{Device, DeviceError, DeviceId, DeviceStatus, Effect, Lighting, Rgb, Setting, SettingValue};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const ID: &str = "govee-strip";
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SCAN_PORT: u16 = 4001;
const REPLY_PORT: u16 = 4002;
const COMMAND_PORT: u16 = 4003;
/// Medido en la tira de verdad: a 50 ms ya empieza a ir con retraso.
const EVERY: Duration = Duration::from_millis(66);
/// Espacio entre órdenes distintas seguidas.
const GAP: Duration = Duration::from_millis(40);
const RETRY: Duration = Duration::from_secs(1);
/// Cuándo se mira si el último color ha llegado, y cuántas veces se repite como mucho.
const CONFIRM: Duration = Duration::from_millis(350);
const TRIES: u32 = 5;
/// Cada cuánto se mira si sigue en la red.
const ALIVE: Duration = Duration::from_secs(5);
/// Al encender el PC la red puede tardar: se la espera este rato.
const PATIENCE: Duration = Duration::from_secs(40);
static NEWEST: AtomicU64 = AtomicU64::new(0);
/// Nexo se está cerrando: ya no sale ningún color.
static CLOSING: AtomicBool = AtomicBool::new(false);
/// Dónde estaba la tira la última vez: al apagar el PC no hay tiempo de buscarla.
const LAST_SEEN: &str = "luces-escritorio.txt";

fn last_seen() -> std::path::PathBuf {
    crate::transport::data_dir().join(LAST_SEEN)
}

/// Solo vale una dirección de casa.
fn home_address(text: &str) -> Option<Ipv4Addr> {
    text.trim().parse::<Ipv4Addr>().ok().filter(|a| a.is_private())
}

/// Apaga la tira al cerrar Nexo o apagar el PC. Desde aquí este programa no le manda nada más.
/// `false` si nunca se la ha encontrado.
pub fn switch_off() -> bool {
    CLOSING.store(true, Ordering::SeqCst);
    let Some(at) = std::fs::read_to_string(last_seen()).ok().and_then(|t| home_address(&t)) else { return false };
    switch_off_at((at, COMMAND_PORT).into())
}

fn switch_off_at(at: std::net::SocketAddr) -> bool {
    let Ok(s) = UdpSocket::bind("0.0.0.0:0") else { return false };
    // Por Wi-Fi se pierden órdenes, y puede quedar algún color por el camino: se repite.
    let mut sent = false;
    for i in 0..5 {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(120));
        }
        sent |= s.send_to(turn(false).as_bytes(), at).is_ok();
    }
    sent
}

/// Estado que cuenta la tira.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub on: bool,
    pub brightness: u8,
    pub color: [u8; 3],
}

pub trait Link: Send {
    /// Busca la tira en la red.
    fn find(&mut self) -> bool;
    fn send(&mut self, msg: &str);
    /// Pregunta su estado; `None` si no contesta.
    fn report(&mut self) -> Option<Report>;
}

fn turn(on: bool) -> String {
    format!(r#"{{"msg":{{"cmd":"turn","data":{{"value":{}}}}}}}"#, on as u8)
}
const FULL: &str = r#"{"msg":{"cmd":"brightness","data":{"value":100}}}"#;
fn colour([r, g, b]: [u8; 3]) -> String {
    format!(r#"{{"msg":{{"cmd":"colorwc","data":{{"color":{{"r":{r},"g":{g},"b":{b}}},"colorTemInKelvin":0}}}}}}"#)
}

fn number(text: &str, key: &str) -> Option<u8> {
    let rest = text.split_once(&format!("\"{key}\":"))?.1.trim_start();
    rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())].parse().ok()
}

fn parse(text: &str) -> Option<Report> {
    if !text.contains("\"devStatus\"") {
        return None;
    }
    let n = |k| number(text, k);
    Some(Report { on: n("onOff")? == 1, brightness: n("brightness")?, color: [n("r")?, n("g")?, n("b")?] })
}

/// Direcciones de este PC en las que puede estar la tira, primero la que sale a internet.
/// No se pregunta a Windows por dónde se llega al grupo: puede contestar que por el propio PC.
fn addresses() -> Vec<Ipv4Addr> {
    use std::net::ToSocketAddrs;
    // `connect` en UDP no manda nada: solo elige la tarjeta de red.
    let out = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("1.1.1.1:53").and_then(|_| s.local_addr())).ok().map(|a| a.ip());
    let all = std::env::var("COMPUTERNAME").ok().and_then(|n| (n.as_str(), 0).to_socket_addrs().ok()).into_iter().flatten().map(|a| a.ip());
    at_home(out.into_iter().chain(all))
}

/// Solo las de una red de casa, sin repetir.
fn at_home(ips: impl Iterator<Item = IpAddr>) -> Vec<Ipv4Addr> {
    let mut v = vec![];
    for ip in ips {
        match ip {
            IpAddr::V4(a) if a.is_private() && !v.contains(&a) => v.push(a),
            _ => {}
        }
    }
    v
}

#[derive(Default)]
pub struct LanLink {
    socket: Option<UdpSocket>,
    at: Option<IpAddr>,
    /// Con varias redes (cable, Wi-Fi, máquinas virtuales) se prueba una cada vez.
    turn: usize,
}

impl LanLink {
    fn open(mine: Ipv4Addr) -> Option<UdpSocket> {
        let s = UdpSocket::bind((mine, REPLY_PORT)).ok()?;
        s.join_multicast_v4(&GROUP, &mine).ok()?;
        s.set_read_timeout(Some(Duration::from_millis(100))).ok()?;
        Some(s)
    }

    /// Lee hasta `wait` y devuelve lo primero que interese.
    fn listen<T>(&self, wait: Duration, mut take: impl FnMut(&str, IpAddr) -> Option<T>) -> Option<T> {
        let s = self.socket.as_ref()?;
        let until = Instant::now() + wait;
        let mut buf = [0u8; 2048];
        while Instant::now() < until {
            if let Ok((n, from)) = s.recv_from(&mut buf) {
                if let Some(v) = std::str::from_utf8(&buf[..n]).ok().and_then(|t| take(t, from.ip())) {
                    return Some(v);
                }
            }
        }
        None
    }
}

impl Link for LanLink {
    fn find(&mut self) -> bool {
        // Se abre de nuevo cada vez: la red del PC puede haber cambiado.
        self.socket = None;
        let mine = addresses();
        self.socket = mine.get(self.turn % mine.len().max(1)).and_then(|a| LanLink::open(*a));
        let Some(s) = &self.socket else { return false };
        let before = self.at.take();
        // Por Wi-Fi se pierden mensajes sueltos: se pregunta varias veces, también donde estaba.
        for _ in 0..5 {
            let ask = br#"{"msg":{"cmd":"scan","data":{"account_topic":"reserve"}}}"#;
            let _ = s.send_to(ask, (GROUP, SCAN_PORT));
            if let Some(at) = before {
                let _ = s.send_to(ask, (at, SCAN_PORT));
            }
            self.at = self.listen(Duration::from_millis(300), |t, from| (t.contains("\"scan\"") && t.contains("\"sku\"")).then_some(from));
            if self.at.is_some() {
                break;
            }
        }
        match self.at {
            None => self.turn = self.turn.wrapping_add(1),
            Some(at) if self.at != before => {
                let _ = std::fs::write(last_seen(), at.to_string());
            }
            _ => {}
        }
        self.at.is_some()
    }
    fn send(&mut self, msg: &str) {
        if CLOSING.load(Ordering::SeqCst) {
            return;
        }
        if let (Some(s), Some(at)) = (&self.socket, self.at) {
            let _ = s.send_to(msg.as_bytes(), (at, COMMAND_PORT));
        }
    }
    fn report(&mut self) -> Option<Report> {
        let at = self.at?;
        // Fuera respuestas viejas.
        if let Some(s) = &self.socket {
            let _ = s.set_nonblocking(true);
            while s.recv_from(&mut [0u8; 2048]).is_ok() {}
            let _ = s.set_nonblocking(false);
        }
        self.send(r#"{"msg":{"cmd":"devStatus","data":{}}}"#);
        self.listen(Duration::from_millis(400), |t, from| if from == at { parse(t) } else { None })
    }
}

/// Modo de prueba: nada sale a la red.
struct DryLink(Report);

impl Link for DryLink {
    fn find(&mut self) -> bool {
        true
    }
    fn send(&mut self, _: &str) {}
    fn report(&mut self) -> Option<Report> {
        Some(self.0)
    }
}

/// Lo que se le pide: apagada (`None`) o un color.
type Want = Option<[u8; 3]>;

struct State {
    want: Option<Want>,
    status: DeviceStatus,
    stop: bool,
}

pub struct Strip {
    white: Rgb,
    last: Option<Lighting>,
    shared: Arc<(Mutex<State>, Condvar)>,
}

impl Strip {
    pub fn new(link: Box<dyn Link>) -> Strip {
        Strip::counted(link, &NEWEST)
    }

    fn counted(link: Box<dyn Link>, newest: &'static AtomicU64) -> Strip {
        let shared = Arc::new((Mutex::new(State { want: None, status: DeviceStatus::Disconnected, stop: false }), Condvar::new()));
        let s = shared.clone();
        let turn = newest.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = std::thread::Builder::new().name("tira Govee".into()).spawn(move || run(link, &s, newest, turn));
        Strip { white: Rgb::new(255, 255, 255), last: None, shared }
    }
}

fn arrived(want: Want, r: Report) -> bool {
    match want {
        None => !r.on,
        Some(c) => r.on && r.brightness == 100 && r.color == c,
    }
}

fn run(mut link: Box<dyn Link>, shared: &(Mutex<State>, Condvar), newest: &AtomicU64, turn_no: u64) {
    let (lock, bell) = shared;
    let mut found = false;
    // `lit`: encendida y al 100 %, así que basta con mandar colores.
    let mut lit = false;
    let mut sent: Option<Want> = None;
    let mut sent_at: Option<Instant> = None;
    let (mut tries, mut misses) = (0, 0);
    let mut seen = Instant::now();
    let mut stopped: Option<Instant> = None;
    loop {
        let mut g = lock.lock().unwrap();
        if found && g.want == sent && !g.stop {
            g = bell.wait_timeout(g, if sent_at.is_some() { CONFIRM } else { RETRY }).unwrap().0;
        }
        let (want, stop) = (g.want, g.stop);
        drop(g);
        // Hay otra más nueva: esta deja libre el puerto.
        if newest.load(Ordering::SeqCst) != turn_no || CLOSING.load(Ordering::SeqCst) {
            return;
        }
        if stop {
            let since = *stopped.get_or_insert_with(Instant::now);
            if want.is_none() || (want == sent && sent_at.is_none()) || since.elapsed() > PATIENCE {
                return;
            }
        }
        if !found {
            found = link.find();
            lock.lock().unwrap().status = if found { DeviceStatus::Ok } else { DeviceStatus::Disconnected };
            if !found {
                std::thread::sleep(RETRY);
                continue;
            }
            (lit, sent, sent_at, misses, seen) = (false, None, None, 0, Instant::now());
        }
        let mut check = seen.elapsed() >= ALIVE;
        match want {
            Some(w) if want != sent => {
                match w {
                    None => {
                        link.send(&turn(false));
                        lit = false;
                    }
                    Some(c) => {
                        if !lit {
                            link.send(&turn(true));
                            std::thread::sleep(GAP);
                            link.send(FULL);
                            std::thread::sleep(GAP);
                            lit = true;
                        }
                        link.send(&colour(c));
                    }
                }
                sent = want;
                sent_at = Some(Instant::now());
                std::thread::sleep(EVERY);
            }
            _ => check |= sent_at.is_some_and(|t| t.elapsed() >= CONFIRM),
        }
        if !check {
            if stop {
                std::thread::sleep(GAP);
            }
            continue;
        }
        seen = Instant::now();
        match link.report() {
            None => {
                misses += 1;
                if misses >= 3 {
                    found = false;
                    lock.lock().unwrap().status = DeviceStatus::Disconnected;
                } else {
                    seen = Instant::now().checked_sub(ALIVE).unwrap_or(seen); // Se vuelve a preguntar ya.
                }
            }
            Some(r) => {
                misses = 0;
                // Una vez confirmado no se insiste: así se puede cambiar también desde el móvil.
                if sent_at.is_some_and(|t| t.elapsed() >= CONFIRM) {
                    if sent.is_some_and(|w| arrived(w, r)) || tries >= TRIES {
                        (sent_at, tries) = (None, 0);
                    } else {
                        (sent, sent_at, lit) = (None, None, false);
                        tries += 1;
                    }
                }
            }
        }
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap().stop = true;
        self.shared.1.notify_all();
    }
}

impl Device for Strip {
    fn id(&self) -> DeviceId {
        DeviceId(ID.into())
    }
    fn name(&self) -> String {
        "Luces del escritorio".into()
    }
    fn status(&self) -> DeviceStatus {
        self.shared.0.lock().unwrap().status
    }
    fn lighting_effects(&self) -> &'static [Effect] {
        &[Effect::Static, Effect::Off]
    }
    fn fast_lighting(&self) -> bool {
        true
    }
    fn own_fade(&self) -> bool {
        true
    }
    fn set_lighting(&mut self, l: &Lighting) -> Result<(), DeviceError> {
        self.last = Some(*l);
        let l = l.clamped();
        let k = crate::msi::corrected(l.color, self.white);
        let scale = |v: u8| (v as u16 * l.brightness as u16 / 100) as u8;
        let want = (l.effect != Effect::Off).then(|| [scale(k.r), scale(k.g), scale(k.b)]);
        self.shared.0.lock().unwrap().want = Some(want);
        self.shared.1.notify_all();
        Ok(())
    }
    fn settings(&mut self) -> Vec<Setting> {
        white_settings(self.white)
    }
    fn apply_setting(&mut self, key: &str, v: &SettingValue) -> Result<(), DeviceError> {
        set_white(&mut self.white, key, v)?;
        match self.last {
            Some(l) => self.set_lighting(&l),
            None => Ok(()),
        }
    }
}

/// Siempre está en la lista: se la busca en segundo plano y sale «Desconectado» hasta que contesta.
pub fn detect_strip(dry_run: bool) -> Strip {
    if dry_run {
        return Strip::new(Box::new(DryLink(Report { on: true, brightness: 100, color: [0; 3] })));
    }
    Strip::new(Box::<LanLink>::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        there: bool,
        /// Cuántas de las próximas órdenes se pierden.
        lose: usize,
        report: Option<Report>,
        log: Vec<String>,
    }
    #[derive(Clone, Default)]
    struct FakeLink(Arc<Mutex<Fake>>);
    impl Link for FakeLink {
        fn find(&mut self) -> bool {
            self.0.lock().unwrap().there
        }
        fn send(&mut self, msg: &str) {
            let mut f = self.0.lock().unwrap();
            if f.lose > 0 {
                f.lose -= 1;
                return;
            }
            f.log.push(msg.into());
            let mut r = f.report.unwrap();
            if msg.contains("turn") {
                r.on = number(msg, "value") == Some(1);
            } else if msg.contains("brightness") {
                r.brightness = number(msg, "value").unwrap();
            } else {
                r.color = ["r", "g", "b"].map(|k| number(msg, k).unwrap());
            }
            f.report = Some(r);
        }
        fn report(&mut self) -> Option<Report> {
            let f = self.0.lock().unwrap();
            f.there.then_some(f.report).flatten()
        }
    }
    fn strip(there: bool) -> (Strip, FakeLink) {
        let f = FakeLink::default();
        *f.0.lock().unwrap() = Fake { there, report: Some(Report { on: false, brightness: 40, color: [1, 2, 3] }), ..Default::default() };
        (Strip::counted(Box::new(f.clone()), Box::leak(Box::default())), f)
    }
    fn fixed(r: u8, g: u8, b: u8, brightness: u8) -> Lighting {
        Lighting { effect: Effect::Static, color: Rgb::new(r, g, b), brightness }
    }
    fn wait(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    impl FakeLink {
        fn now(&self) -> Report {
            self.0.lock().unwrap().report.unwrap()
        }
    }

    #[test]
    fn looks_for_the_strip_at_home_and_never_inside_the_pc() {
        let ips = ["127.0.0.1", "192.168.1.20", "::1", "169.254.3.4", "172.20.0.1", "192.168.1.20", "8.8.8.8"].map(|a| a.parse().unwrap());
        assert_eq!(at_home(ips.into_iter()), [Ipv4Addr::new(192, 168, 1, 20), Ipv4Addr::new(172, 20, 0, 1)]);
    }

    #[test]
    fn switching_off_repeats_the_order_where_the_strip_was() {
        let there = UdpSocket::bind("127.0.0.1:0").unwrap();
        there.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        let start = Instant::now();
        assert!(switch_off_at(there.local_addr().unwrap()));
        assert!(start.elapsed() < Duration::from_secs(2), "Windows no espera mucho al apagarse");
        let mut buf = [0u8; 256];
        for _ in 0..5 {
            let (n, _) = there.recv_from(&mut buf).unwrap();
            assert_eq!(std::str::from_utf8(&buf[..n]).unwrap(), turn(false));
        }
    }

    #[test]
    fn only_a_home_address_is_remembered() {
        assert_eq!(home_address("192.168.1.40\n"), Some(Ipv4Addr::new(192, 168, 1, 40)));
        assert!(home_address("8.8.8.8").is_none() && home_address("basura").is_none() && home_address("").is_none());
    }

    #[test]
    fn understands_what_the_real_strip_says() {
        let t = r#"{"msg":{"cmd":"devStatus","data":{"onOff":1,"brightness":100,"color":{"r":255,"g":222,"b":173},"colorTemInKelvin":0}}}"#;
        assert_eq!(parse(t), Some(Report { on: true, brightness: 100, color: [255, 222, 173] }));
        assert_eq!(parse(r#"{"msg":{"cmd":"scan","data":{"sku":"H6159"}}}"#), None);
        assert_eq!(parse("basura \"devStatus\""), None);
    }

    #[test]
    fn turns_on_at_full_and_dims_with_the_colour() {
        let (mut d, f) = strip(true);
        d.set_lighting(&fixed(200, 100, 0, 50)).unwrap();
        wait(400);
        assert_eq!(f.now(), Report { on: true, brightness: 100, color: [100, 50, 0] });
        assert_eq!(d.status(), DeviceStatus::Ok);
        d.set_lighting(&Lighting { effect: Effect::Off, ..fixed(1, 1, 1, 100) }).unwrap();
        wait(200);
        assert!(!f.now().on);
        d.set_lighting(&fixed(9, 9, 9, 100)).unwrap();
        wait(300);
        assert_eq!(f.now(), Report { on: true, brightness: 100, color: [9, 9, 9] }, "vuelve a encenderse");
    }

    #[test]
    fn lost_orders_are_repeated() {
        let (mut d, f) = strip(true);
        f.0.lock().unwrap().lose = 5;
        d.set_lighting(&fixed(10, 20, 30, 100)).unwrap();
        wait(2500);
        assert_eq!(f.now(), Report { on: true, brightness: 100, color: [10, 20, 30] });
    }

    #[test]
    fn a_change_from_the_phone_is_respected() {
        let (mut d, f) = strip(true);
        d.set_lighting(&fixed(10, 20, 30, 100)).unwrap();
        wait(1000);
        f.0.lock().unwrap().report = Some(Report { on: true, brightness: 100, color: [7, 7, 7] });
        wait(6500);
        assert_eq!(f.now().color, [7, 7, 7]);
    }

    #[test]
    fn an_animation_goes_at_the_pace_the_strip_can_follow() {
        let (mut d, f) = strip(true);
        for i in 0..100u8 {
            d.set_lighting(&fixed(i, 0, 0, 100)).unwrap();
            wait(10);
        }
        wait(300);
        let n = f.0.lock().unwrap().log.len();
        assert!((8..=22).contains(&n), "{n} órdenes");
        assert_eq!(f.now().color, [99, 0, 0], "el último color llega siempre");
    }

    #[test]
    fn the_colour_arrives_when_the_strip_shows_up_later() {
        // Al encender el PC el agente suelta el aparato enseguida, quizá antes de tener red.
        let (mut d, f) = strip(false);
        d.set_lighting(&fixed(0, 8, 9, 100)).unwrap();
        wait(100);
        assert_eq!(d.status(), DeviceStatus::Disconnected);
        drop(d);
        f.0.lock().unwrap().there = true;
        wait(1600);
        assert_eq!(f.now().color, [0, 8, 9]);
    }

    #[test]
    fn unplugged_strip_is_disconnected_and_comes_back() {
        let (mut d, f) = strip(true);
        d.set_lighting(&fixed(5, 6, 7, 100)).unwrap();
        wait(900);
        f.0.lock().unwrap().there = false;
        wait(8500);
        assert_eq!(d.status(), DeviceStatus::Disconnected);
        *f.0.lock().unwrap() = Fake { there: true, report: Some(Report { on: true, brightness: 100, color: [255; 3] }), ..Default::default() };
        wait(1600);
        assert_eq!((d.status(), f.now().color), (DeviceStatus::Ok, [5, 6, 7]), "recupera su color");
    }

    #[test]
    fn the_white_can_be_corrected() {
        let (mut d, f) = strip(true);
        d.set_lighting(&fixed(255, 255, 255, 100)).unwrap();
        d.apply_setting("white_g", &SettingValue::Int(200)).unwrap();
        wait(400);
        assert_eq!(f.now().color, [255, 200, 255]);
        assert_eq!(d.settings().len(), 3);
    }
}
