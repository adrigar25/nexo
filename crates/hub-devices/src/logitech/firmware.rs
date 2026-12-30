//! Versión que lleva grabada cada aparato Logitech. Solo se pregunta: aquí no se graba nada.
//!
//! Ratón: HID++ 2.0, función 0x0003. Receptor: HID++ 1.0, registro F1 (lectura). Cascos: los mensajes de la página FFA0
//! descritos en Solaar (`base.py`, `centurion.py`), función 0x0100, a los cascos a través del receptor.

use super::hidpp::{HidppDevice, VERSIONS_SW_ID};
use super::{hidpp_long, hidpp_short, wired_mouse};
use crate::transport::{enumerate_hid, open_hid, HidTransport};
use std::time::{Duration, Instant};

const DEVICE_INFO: u16 = 0x0003;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Versions {
    /// `None` si no está o está dormido.
    pub mouse: Option<String>,
    pub receiver: Option<String>,
    pub headset: Option<String>,
}

/// `32 05 0029` → `32.5.29`: los números van escritos en hexadecimal.
fn text(major: u8, minor: u8, build: [u8; 2]) -> String {
    format!("{major:x}.{minor:x}.{:x}", u16::from_be_bytes(build))
}

fn mouse(d: &mut HidppDevice) -> Option<String> {
    let f = d.feature_index(DEVICE_INFO).ok()??;
    let parts = d.call(f, 0, &[]).ok()?[0];
    // Lleva varios programas; el suyo es el de tipo 0 (los demás: arranque, radio…).
    (0..parts.min(8)).find_map(|i| d.call(f, 1, &[i]).ok().filter(|r| r[0] & 0x0F == 0)).map(|r| text(r[4], r[5], [r[6], r[7]]))
}

/// Pregunta y espera hasta `wait` a que `take` reconozca la respuesta.
fn ask<T>(t: &mut dyn HidTransport, msg: &[u8], wait: Duration, take: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
    t.write(msg).ok()?;
    let end = Instant::now() + wait;
    let mut b = [0u8; 64];
    while Instant::now() < end {
        let n = t.read_timeout(&mut b, 40).ok()?;
        if let Some(v) = take(&b[..n]) {
            return Some(v);
        }
    }
    None
}

const WAIT: Duration = Duration::from_millis(600);

fn receiver(short: &mut dyn HidTransport) -> Option<String> {
    let mut read = |what: u8| ask(short, &[0x10, 0xFF, 0x81, 0xF1, what, 0, 0], WAIT, |r| match r {
        [0x10, 0xFF, 0x81, 0xF1, w, a, b, ..] if *w == what => Some([*a, *b]),
        _ => None,
    });
    let [major, minor] = read(1)?;
    Some(text(major, minor, read(2)?))
}

/// Mensaje para los cascos: el receptor se lo pasa.
fn to_headset(msg: &[u8]) -> [u8; 64] {
    let mut f = [0u8; 64];
    f[..8].copy_from_slice(&[0x51, msg.len() as u8 + 6, 0x00, 0x03, 0x1A, 0x00, msg.len() as u8 + 1, 0x00]);
    f[8..8 + msg.len()].copy_from_slice(msg);
    f
}

fn headset(t: &mut dyn HidTransport) -> Option<String> {
    let mut get = |msg: &[u8]| ask(t, &to_headset(msg), WAIT, |r| (r.len() >= 14 && r[0] == 0x51 && r[3..5] == [0x03, 0x10] && r[8..10] == msg[..2]).then(|| [r[10], r[11], r[12], r[13]]));
    // Función 0 de la raíz: ¿en qué sitio está 0x0100? `0E` nos distingue de la pregunta de la batería.
    let [at, ..] = get(&[0x00, 0x0E, 0x01, 0x00])?;
    if at == 0 {
        return None;
    }
    let [major, minor, a, b] = get(&[at, 0x1E, 0x00])?;
    Some(text(major, minor, [a, b]))
}

/// Pregunta a los que haya. Tarda como mucho unos segundos; el ratón dormido no contesta.
/// Sin candado: las luces se pararían mientras se espera, y sus respuestas se distinguen solas.
pub fn versions(dry_run: bool) -> Versions {
    if dry_run {
        return Versions::default();
    }
    let infos = enumerate_hid();
    let open = |i: Option<&crate::transport::HidInfo>| i.and_then(|i| open_hid(i, false).ok());
    let receiver = open(hidpp_short(&infos, 0xC547)).and_then(|mut t| receiver(t.as_mut()));
    let air = open(hidpp_long(&infos, 0xC547)).zip(open(hidpp_short(&infos, 0xC547))).map(|(l, s)| HidppDevice::new(l, 0x01).with_short_reader(s));
    let cable = open(wired_mouse(&infos)).map(|t| HidppDevice::new(t, 0xFF));
    let mouse = [cable, air].into_iter().flatten().find_map(|mut d| {
        d.set_timeout(WAIT);
        mouse(&mut d.with_sw_id(VERSIONS_SW_ID))
    });
    let headset = open(infos.iter().find(|i| i.vid == 0x046D && i.pid == 0x0AF7 && i.usage_page == 0xFFA0)).and_then(|mut t| headset(t.as_mut()));
    Versions { mouse, receiver, headset }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::FakeTransport;

    fn with(replies: &[&[u8]]) -> FakeTransport {
        let f = FakeTransport::default();
        f.handle().lock().unwrap().responses.extend(replies.iter().map(|r| {
            let mut r = r.to_vec();
            r.resize(if r[0] == 0x51 { 64 } else { 7 }, 0);
            r
        }));
        f
    }

    /// Respuestas de los aparatos de verdad.
    #[test]
    fn reads_the_receiver() {
        let mut f = with(&[&[0x10, 0xFF, 0x81, 0xF1, 1, 4, 2], &[0x10, 0xFF, 0x81, 0xF1, 2, 0, 9]]);
        assert_eq!(receiver(&mut f).as_deref(), Some("4.2.9"));
        for w in &f.handle().lock().unwrap().written {
            assert_eq!(w[2], 0x81, "solo se lee");
        }
    }

    #[test]
    fn reads_the_headset_through_its_receiver() {
        let mut f = with(&[
            &[0x51, 3, 0, 3, 0x1A],
            &[0x51, 0x0B, 0, 3, 0x10, 0, 6, 0, 0, 0x0E, 3, 0, 5, 0],
            &[0x51, 0x0B, 0, 3, 0x10, 0, 5, 0, 4, 0x0A, 94, 0, 0],
            &[0x51, 0x0D, 0, 3, 0x10, 0, 8, 0, 3, 0x1E, 1, 2, 0, 2],
        ]);
        assert_eq!(headset(&mut f).as_deref(), Some("1.2.2"), "la batería por medio no confunde");
    }

    #[test]
    fn numbers_are_written_in_hexadecimal() {
        assert_eq!(text(0x32, 0x05, [0x00, 0x29]), "32.5.29");
    }
}
