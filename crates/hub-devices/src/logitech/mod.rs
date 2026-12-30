//! Ratón y cascos Logitech.
pub mod firmware;
pub mod headset;
pub mod hidpp;
pub mod mouse;

use crate::conflict::SystemProcesses;
use crate::transport::{enumerate_hid, open_hid, HidInfo};
use hidpp::HidppDevice;
use hub_core::Device;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub use headset::LogiHeadset;
pub use mouse::LogiMouse;

fn hidpp_short(infos: &[HidInfo], pid: u16) -> Option<&HidInfo> {
    infos.iter().find(|i| i.vid == 0x046D && i.pid == pid && i.usage_page == 0xFF00 && i.usage == 0x0001)
}

fn hidpp_long(infos: &[HidInfo], pid: u16) -> Option<&HidInfo> {
    infos.iter().find(|i| i.vid == 0x046D && i.pid == pid && i.usage_page == 0xFF00 && i.usage == 0x0002)
}

/// Ratón Logitech enchufado por su cable: los ratones con cable usan los números C0xx y los receptores, C5xx.
fn wired_mouse(infos: &[HidInfo]) -> Option<&HidInfo> {
    infos.iter().find(|i| i.vid == 0x046D && i.pid >> 8 == 0xC0 && i.usage_page == 0xFF00 && i.usage == 0x0002)
}

/// Busca el ratón por cable cada pocos segundos y en otro hilo: mirar los USB tarda y las luces darían un salto.
fn find_wired(dry_run: bool) -> mouse::FindWired {
    const EVERY: Duration = Duration::from_secs(5);
    let mut asked: Option<(Instant, Option<Receiver<Option<HidInfo>>>)> = None;
    Box::new(move || {
        if let Some((_, rx)) = asked.as_mut() {
            if let Some(found) = rx.as_ref().and_then(|r| r.try_recv().ok()) {
                *rx = None;
                return found.and_then(|i| open_hid(&i, dry_run).ok()).map(|t| HidppDevice::new(t, 0xFF));
            }
        }
        if asked.as_ref().is_none_or(|(t, _)| t.elapsed() >= EVERY) {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(wired_mouse(&enumerate_hid()).cloned()));
            asked = Some((Instant::now(), Some(rx)));
        }
        None
    })
}

/// La batería cambia despacio: preguntar menos también gasta menos.
const BATTERY_EVERY: Duration = Duration::from_secs(5);

/// Ratón por el receptor C547 y cascos 0AF7 (que aparecen aunque no den la batería).
pub fn detect_logitech(infos: &[HidInfo], dry_run: bool) -> Vec<Box<dyn Device>> {
    let mut out: Vec<Box<dyn Device>> = Vec::new();
    // Se escribe por la colección larga; las respuestas del receptor llegan por la corta.
    if let Some(info) = hidpp_long(infos, 0xC547) {
        if let Ok(t) = open_hid(info, dry_run) {
            let mut dev = HidppDevice::new(t, 0x01);
            if let Some(s) = hidpp_short(infos, 0xC547).and_then(|i| open_hid(i, dry_run).ok()) {
                dev = dev.with_short_reader(s);
            }
            out.push(Box::new(LogiMouse::from_dev(dev, Box::new(SystemProcesses)).or_wired(find_wired(dry_run)).ask_every(BATTERY_EVERY)));
        }
    }
    if infos.iter().any(|i| i.vid == 0x046D && i.pid == 0x0AF7) {
        let t = infos.iter().find(|i| i.vid == 0x046D && i.pid == 0x0AF7 && i.usage_page == 0xFFA0).and_then(|i| open_hid(i, dry_run).ok());
        out.push(Box::new(LogiHeadset::new(t)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cable_is_not_the_receiver_nor_the_headset() {
        let i = |pid, usage| HidInfo { vid: 0x046D, pid, usage_page: 0xFF00, usage, interface: 2, path: String::new() };
        let mut all = vec![i(0xC547, 1), i(0xC547, 2), i(0x0AF7, 2), i(0xC09B, 1)];
        assert!(wired_mouse(&all).is_none());
        all.push(i(0xC09B, 2));
        assert_eq!(wired_mouse(&all).map(|i| i.pid), Some(0xC09B));
    }
}
