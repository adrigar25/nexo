//! Ratón Logitech por el receptor LIGHTSPEED (046D:C547), índice 0x01.
//! Formatos de DPI y frecuencia (clásicos y extendidos) según Solaar,
//! `lib/logitech_receiver/settings_templates.py` (commit e7304c4).

use super::hidpp::HidppDevice;
use crate::apps::G_HUB;
use crate::conflict::{blocking_app, ProcessList};
use crate::transport::HidTransport;
use hub_core::battery::Charge;
use std::time::{Duration, Instant};
use hub_core::{
    Device, DeviceError, DeviceId, DeviceStatus, OfficialApp, Sensor, Setting, SettingOptions, SettingValue,
};

const BATTERY_UNIFIED: u16 = 0x1004;
const BATTERY_STATUS: u16 = 0x1000;
const ADJUSTABLE_DPI: u16 = 0x2201;
const EXTENDED_DPI: u16 = 0x2202;
const REPORT_RATE: u16 = 0x8060;
const EXTENDED_REPORT_RATE: u16 = 0x8061;
/// Paso del selector de DPI en la interfaz.
const UI_DPI_STEP: i64 = 50;

/// Valores de DPI admitidos, en tramos `(desde, hasta, paso)`.
#[derive(Debug, Clone, PartialEq)]
struct DpiList(Vec<(u16, u16, u16)>);

impl DpiList {
    /// Lista HID++: valores u16 big-endian hasta un 0; `0xE000 | paso` seguido de `último`
    /// añade los valores desde el anterior + paso hasta `último`.
    fn parse(bytes: &[u8]) -> Option<DpiList> {
        let vals: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).take_while(|v| *v != 0).collect();
        let mut segs: Vec<(u16, u16, u16)> = Vec::new();
        let mut i = 0;
        while i < vals.len() {
            let v = vals[i];
            if v >> 13 == 0b111 {
                let step = v & 0x1FFF;
                let last = *vals.get(i + 1)?;
                let prev = segs.last()?.1;
                if step == 0 || last <= prev {
                    return None;
                }
                segs.push((prev + step, last, step));
                i += 2;
            } else {
                segs.push((v, v, 1));
                i += 1;
            }
        }
        (!segs.is_empty()).then_some(DpiList(segs))
    }

    fn allows(&self, v: i64) -> bool {
        self.0.iter().any(|&(a, b, s)| v >= a as i64 && v <= b as i64 && (v - a as i64) % s as i64 == 0)
    }

    fn options(&self) -> SettingOptions {
        let min = self.0.iter().map(|s| s.0).min().unwrap_or(0) as i64;
        let max = self.0.iter().map(|s| s.1).max().unwrap_or(0) as i64;
        SettingOptions::Range { min, max, step: UI_DPI_STEP }
    }
}

#[derive(Debug, Clone)]
enum Dpi {
    /// 0x2201: función 2 lee, función 3 escribe `[0, hi, lo]`.
    Classic { idx: u8, list: DpiList },
    /// 0x2202: función 5 lee, función 6 escribe `[0, X, Y, LOD]`.
    Extended { idx: u8, list: DpiList, y: bool, lod: bool },
}

#[derive(Debug, Clone)]
enum Rate {
    /// 0x8060: función 1 lee los ms, función 2 escribe los ms.
    Classic { idx: u8, choices: Vec<(&'static str, u8)> },
    /// 0x8061: función 2 lee el índice, función 3 lo escribe.
    Extended { idx: u8, choices: Vec<(&'static str, u8)> },
}

impl Rate {
    fn choices(&self) -> &[(&'static str, u8)] {
        match self {
            Rate::Classic { choices, .. } | Rate::Extended { choices, .. } => choices,
        }
    }
}

const CLASSIC_RATES: [(&str, u8); 4] = [("1000 Hz", 1), ("500 Hz", 2), ("250 Hz", 4), ("125 Hz", 8)];
/// Índice de 0x8061 → frecuencia (0 = 8 ms … 6 = 125 µs).
const EXTENDED_RATES: [(&str, u8); 7] =
    [("8000 Hz", 6), ("4000 Hz", 5), ("2000 Hz", 4), ("1000 Hz", 3), ("500 Hz", 2), ("250 Hz", 1), ("125 Hz", 0)];

/// Espera para la batería: despierto contesta en unos 10 ms.
const QUICK: Duration = Duration::from_millis(300);
/// Silencios seguidos antes de darlo por dormido.
const ASLEEP: u8 = 3;

/// Busca el ratón enchufado por cable. No espera: si aún no se sabe, `None`.
pub type FindWired = Box<dyn FnMut() -> Option<HidppDevice> + Send>;

pub struct LogiMouse {
    /// Lo último que se supo: el ratón se duerme al rato de no usarlo y deja de contestar.
    last: Option<Charge>,
    last_settings: Vec<Setting>,
    /// Preguntas seguidas sin respuesta.
    misses: u8,
    asked: Option<Instant>,
    every: Duration,
    dev: HidppDevice,
    /// Con el cable puesto el ratón deja el receptor y pasa a ser otro aparato USB: aquí se guarda el receptor mientras.
    receiver: Option<HidppDevice>,
    find_wired: Option<FindWired>,
    procs: Box<dyn ProcessList + Send>,
    status: DeviceStatus,
    probed: bool,
    battery: Option<(u8, u8)>, // (índice, función)
    dpi: Option<Dpi>,
    rate: Option<Rate>,
}

impl LogiMouse {
    /// Ratón aún sin preguntar: si está apagado, se vuelve a intentar en cada lectura.
    pub fn new(transport: Box<dyn HidTransport>, procs: Box<dyn ProcessList + Send>) -> LogiMouse {
        LogiMouse::from_dev(HidppDevice::new(transport, 0x01), procs)
    }

    pub fn from_dev(dev: HidppDevice, procs: Box<dyn ProcessList + Send>) -> LogiMouse {
        LogiMouse { last: None, last_settings: vec![], misses: 0, asked: None, every: Duration::ZERO, dev, receiver: None, find_wired: None, procs, status: DeviceStatus::Disconnected, probed: false, battery: None, dpi: None, rate: None }
    }

    pub fn or_wired(mut self, find: FindWired) -> LogiMouse {
        self.find_wired = Some(find);
        self
    }

    /// Cada cuánto se pregunta la batería mientras contesta.
    pub fn ask_every(mut self, every: Duration) -> LogiMouse {
        self.every = every;
        self
    }

    /// Lee la batería sin esperar mucho: mientras se espera, las luces están paradas.
    fn quick_battery(&mut self) -> Option<Charge> {
        let usual = self.dev.set_timeout(QUICK);
        let b = self.read_battery();
        self.dev.set_timeout(usual);
        b
    }

    /// El ratón no contesta por donde estaba: prueba por el cable, o vuelve al receptor. `true` si ha cambiado.
    fn switch_link(&mut self) -> bool {
        if let Some(r) = self.receiver.take() {
            self.dev = r;
        } else if let Some(wired) = self.find_wired.as_mut().and_then(|f| f()) {
            self.receiver = Some(std::mem::replace(&mut self.dev, wired));
        } else {
            return false;
        }
        self.probed = false;
        true
    }

    fn read_battery(&mut self) -> Option<Charge> {
        self.ensure().ok()?;
        let (i, f) = self.battery?;
        let r = self.dev.call(i, f, &[]);
        // Estado: 0 gastando, 1 cargando, 2 casi llena, 3 llena, 4 carga lenta; el resto, errores.
        self.track(r).ok().map(|p| Charge::new(p[0], self.receiver.is_some() || matches!(p[2], 1..=4)))
    }

    /// Pregunta al ratón qué funciones tiene. Falla si no responde.
    pub fn open(transport: Box<dyn HidTransport>, procs: Box<dyn ProcessList + Send>) -> Result<LogiMouse, DeviceError> {
        let mut m = LogiMouse::new(transport, procs);
        m.probe()?;
        Ok(m)
    }

    /// Lee una lista de DPI por páginas hasta que acaba en `00 00`.
    fn read_dpi_list(dev: &mut HidppDevice, idx: u8, function: u8, skip: usize) -> Result<Option<DpiList>, DeviceError> {
        let mut bytes = Vec::new();
        for page in 0..16u8 {
            let p = dev.call(idx, function, &[0, 0, page])?;
            bytes.extend_from_slice(&p[skip..]);
            if bytes.ends_with(&[0, 0]) {
                break;
            }
        }
        Ok(DpiList::parse(&bytes))
    }

    fn probe(&mut self) -> Result<(), DeviceError> {
        let dev = &mut self.dev;
        let battery = match dev.feature_index(BATTERY_UNIFIED)? {
            Some(i) => Some((i, 1)),
            None => dev.feature_index(BATTERY_STATUS)?.map(|i| (i, 0)),
        };
        let dpi = match dev.feature_index(ADJUSTABLE_DPI)? {
            Some(idx) => Self::read_dpi_list(dev, idx, 1, 1)?.map(|list| Dpi::Classic { idx, list }),
            None => match dev.feature_index(EXTENDED_DPI)? {
                Some(idx) => {
                    let caps = dev.call(idx, 1, &[0])?;
                    let (y, lod) = (caps[2] & 0x01 != 0, caps[2] & 0x02 != 0);
                    Self::read_dpi_list(dev, idx, 2, 3)?.map(|list| Dpi::Extended { idx, list, y, lod })
                }
                None => None,
            },
        };
        let rate = match dev.feature_index(REPORT_RATE)? {
            Some(idx) => {
                let mask = dev.call(idx, 0, &[])?[0];
                let choices = CLASSIC_RATES.iter().copied().filter(|(_, ms)| mask & (1 << (ms - 1)) != 0).collect();
                Some(Rate::Classic { idx, choices })
            }
            None => match dev.feature_index(EXTENDED_REPORT_RATE)? {
                Some(idx) => {
                    let p = dev.call(idx, 1, &[])?;
                    let mask = u16::from_be_bytes([p[0], p[1]]);
                    let choices = EXTENDED_RATES.iter().copied().filter(|(_, i)| mask & (1 << i) != 0).collect();
                    Some(Rate::Extended { idx, choices })
                }
                None => None,
            },
        };
        (self.battery, self.dpi, self.rate, self.probed, self.status) = (battery, dpi, rate, true, DeviceStatus::Ok);
        Ok(())
    }

    fn ensure(&mut self) -> Result<(), DeviceError> {
        if self.probed {
            return Ok(());
        }
        let r = self.probe();
        self.track(r)
    }

    fn track<T>(&mut self, r: Result<T, DeviceError>) -> Result<T, DeviceError> {
        match &r {
            Err(DeviceError::Disconnected) | Err(DeviceError::Io(_)) => self.status = DeviceStatus::Disconnected,
            Ok(_) => self.status = DeviceStatus::Ok,
            _ => {}
        }
        r
    }

    fn read_dpi(&mut self) -> Result<Option<(i64, DpiList)>, DeviceError> {
        Ok(match self.dpi.clone() {
            Some(Dpi::Classic { idx, list }) => {
                let p = self.dev.call(idx, 2, &[0])?;
                Some((u16::from_be_bytes([p[1], p[2]]) as i64, list))
            }
            Some(Dpi::Extended { idx, list, .. }) => {
                let p = self.dev.call(idx, 5, &[0])?;
                let mut x = u16::from_be_bytes([p[1], p[2]]);
                if x == 0 {
                    x = u16::from_be_bytes([p[3], p[4]]); // valor por defecto
                }
                Some((x as i64, list))
            }
            None => None,
        })
    }

    fn write_dpi(&mut self, dpi: i64) -> Result<(), DeviceError> {
        let [hi, lo] = (dpi as u16).to_be_bytes();
        match self.dpi.clone().ok_or(DeviceError::Unsupported)? {
            Dpi::Classic { idx, list } => {
                check_dpi(&list, dpi)?;
                self.dev.call(idx, 3, &[0, hi, lo]).map(|_| ())
            }
            Dpi::Extended { idx, list, y, lod } => {
                check_dpi(&list, dpi)?;
                let cur_lod = if lod { self.dev.call(idx, 5, &[0])?[9] } else { 0 };
                let (yh, yl) = if y { (hi, lo) } else { (0, 0) };
                self.dev.call(idx, 6, &[0, hi, lo, yh, yl, cur_lod]).map(|_| ())
            }
        }
    }

    fn read_rate(&mut self) -> Result<Option<(&'static str, Rate)>, DeviceError> {
        let Some(rate) = self.rate.clone() else { return Ok(None) };
        let v = match rate {
            Rate::Classic { idx, .. } => self.dev.call(idx, 1, &[])?[0],
            Rate::Extended { idx, .. } => self.dev.call(idx, 2, &[])?[0],
        };
        Ok(rate.choices().iter().find(|(_, x)| *x == v).map(|(n, _)| (*n, rate.clone())))
    }
}

fn check_dpi(list: &DpiList, dpi: i64) -> Result<(), DeviceError> {
    if list.allows(dpi) {
        Ok(())
    } else {
        Err(DeviceError::UnexpectedResponse(format!("{dpi} DPI no está en la lista del ratón")))
    }
}

impl Device for LogiMouse {
    fn id(&self) -> DeviceId {
        DeviceId("logi-mouse".into())
    }
    fn name(&self) -> String {
        "Ratón Logitech".into()
    }
    fn status(&self) -> DeviceStatus {
        self.status
    }
    fn sensors(&mut self) -> Vec<Sensor> {
        if self.misses == 0 && self.asked.is_some_and(|t| t.elapsed() < self.every) {
            return Sensor::battery(self.last);
        }
        // Si no contestaba, solo se le llama y se mira si ha dicho algo, sin quedarse esperando.
        let mut b = if self.misses == 0 || self.dev.awake() { self.quick_battery() } else { None };
        if b.is_none() && (self.misses > 0 || self.status == DeviceStatus::Disconnected) && self.switch_link() {
            b = self.quick_battery();
        }
        if b.is_some() {
            (self.last, self.misses, self.asked) = (b, 0, Some(Instant::now()));
        } else if self.misses > 0 || self.status == DeviceStatus::Disconnected {
            self.misses = self.misses.saturating_add(1);
            let resting = self.misses >= ASLEEP || self.last.is_none();
            self.status = if resting { DeviceStatus::Disconnected } else { DeviceStatus::Ok };
            if resting {
                self.last = self.last.map(|c| Charge::new(c.pct, false));
            }
        }
        Sensor::battery(self.last)
    }
    fn settings(&mut self) -> Vec<Setting> {
        if self.misses > 0 {
            return self.last_settings.clone();
        }
        let mut out = Vec::new();
        if self.ensure().is_err() {
            return out;
        }
        let r = self.read_dpi();
        if let Ok(Some((v, list))) = self.track(r) {
            out.push(Setting { key: "dpi".into(), label: "DPI".into(), value: SettingValue::Int(v), options: list.options() });
        }
        let r = self.read_rate();
        if let Ok(Some((name, rate))) = self.track(r) {
            out.push(Setting {
                key: "report_rate".into(),
                label: "Frecuencia de sondeo".into(),
                value: SettingValue::Choice(name.into()),
                options: SettingOptions::Choices(rate.choices().iter().map(|(n, _)| (*n).into()).collect()),
            });
        }
        if !out.is_empty() {
            self.last_settings = out.clone();
        }
        out
    }
    fn apply_setting(&mut self, key: &str, v: &SettingValue) -> Result<(), DeviceError> {
        if let Some(app) = blocking_app(&G_HUB, self.procs.as_ref()) {
            self.status = DeviceStatus::Blocked(app);
            return Err(DeviceError::OfficialAppRunning(app));
        }
        self.ensure()?;
        let r = match key {
            "dpi" => match v {
                SettingValue::Int(n) => self.write_dpi(*n),
                SettingValue::Choice(s) => match s.parse() {
                    Ok(n) => self.write_dpi(n),
                    Err(_) => Err(DeviceError::Unsupported),
                },
            },
            "report_rate" => {
                let rate = self.rate.clone().ok_or(DeviceError::Unsupported)?;
                let SettingValue::Choice(name) = v else { return Err(DeviceError::Unsupported) };
                let val = rate.choices().iter().find(|(n, _)| n == name).ok_or(DeviceError::Unsupported)?.1;
                match rate {
                    Rate::Classic { idx, .. } => self.dev.call(idx, 2, &[val]).map(|_| ()),
                    Rate::Extended { idx, .. } => self.dev.call(idx, 3, &[val]).map(|_| ()),
                }
            }
            _ => Err(DeviceError::Unsupported),
        };
        self.track(r)
    }
    fn official_app(&self) -> Option<&'static OfficialApp> {
        Some(&G_HUB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conflict::ProcessList;
    use crate::logitech::hidpp::tests::resp;
    use crate::transport::FakeTransport;
    use hub_core::{Device, DeviceStatus, SettingOptions, SettingValue};

    struct Procs(Vec<&'static str>);
    impl ProcessList for Procs {
        fn running(&self) -> Vec<String> {
            self.0.iter().map(|s| s.to_string()).collect()
        }
    }

    /// Ratón con 0x1004 en el índice 6, 0x2201 en el 7, 0x8060 en el 8,
    /// DPI de 100 a 25600 en pasos de 50 y 1600 actuales.
    fn mouse(extra: Vec<Vec<u8>>, procs: Vec<&'static str>) -> (LogiMouse, FakeTransport) {
        let fake = FakeTransport::default();
        {
            let h = fake.handle();
            let mut s = h.lock().unwrap();
            for r in [
                resp(1, 0, 0, &[6]),                     // getFeature(0x1004) -> 6
                resp(1, 0, 0, &[7]),                     // getFeature(0x2201) -> 7
                resp(1, 7, 1, &[0, 0x00, 0x64, 0xE0, 0x32, 0x64, 0x00, 0, 0]), // lista: 100, paso 50, 25600
                resp(1, 0, 0, &[8]),                     // getFeature(0x8060) -> 8
                resp(1, 8, 0, &[0x8B]),                  // lista de frecuencias: 1, 2, 4 y 8 ms
            ] {
                s.responses.push_back(r);
            }
            for r in extra {
                s.responses.push_back(r);
            }
        }
        let m = LogiMouse::open(Box::new(fake.clone()), Box::new(Procs(procs))).unwrap();
        (m, fake)
    }

    /// Ratón moderno como el de este PC: 0x1004 en 6, sin 0x2201, 0x2202 en 9 (solo eje X),
    /// sin 0x8060, 0x8061 en 12. DPI en tramos: 100..200 de 1 en 1, ..500 de 2 en 2, ..1000 de 5 en 5.
    fn ext_mouse(extra: Vec<Vec<u8>>) -> (LogiMouse, FakeTransport) {
        let fake = FakeTransport::default();
        {
            let h = fake.handle();
            let mut s = h.lock().unwrap();
            for r in [
                resp(1, 0, 0, &[6]),                // 0x1004
                resp(1, 0, 0, &[0]),                // 0x2201 no
                resp(1, 0, 0, &[9]),                // 0x2202
                resp(1, 9, 1, &[0, 0, 0]),          // capacidades: sin Y, sin LOD
                resp(1, 9, 2, &[0, 0, 0, 0x00, 0x64, 0xE0, 0x01, 0x00, 0xC8, 0xE0, 0x02, 0x01, 0xF4, 0xE0, 0x05, 0x03]),
                resp(1, 9, 2, &[0, 0, 1, 0xE8, 0x00, 0x00]),
                resp(1, 0, 0, &[0]),                // 0x8060 no
                resp(1, 0, 0, &[12]),               // 0x8061
                resp(1, 12, 1, &[0x00, 0x0F]),      // 125, 250, 500 y 1000 Hz
            ] {
                s.responses.push_back(r);
            }
            for r in extra {
                s.responses.push_back(r);
            }
        }
        let m = LogiMouse::open(Box::new(fake.clone()), Box::new(Procs(vec![]))).unwrap();
        (m, fake)
    }

    #[test]
    fn extended_dpi_segments_and_set() {
        let (mut m, f) = ext_mouse(vec![
            resp(1, 9, 5, &[0, 0x03, 0x20, 0x03, 0x20]), // 800 DPI
            resp(1, 12, 2, &[3]),                          // 1 ms
            resp(1, 9, 6, &[]),
        ]);
        let set = m.settings();
        let dpi = set.iter().find(|x| x.key == "dpi").unwrap();
        assert_eq!(dpi.value, SettingValue::Int(800));
        assert_eq!(dpi.options, SettingOptions::Range { min: 100, max: 1000, step: 50 });
        let before = f.handle().lock().unwrap().written.len();
        assert!(m.apply_setting("dpi", &SettingValue::Int(503)).is_err(), "de 500 a 1000 va de 5 en 5");
        assert!(m.apply_setting("dpi", &SettingValue::Int(1200)).is_err());
        assert_eq!(f.handle().lock().unwrap().written.len(), before);
        m.apply_setting("dpi", &SettingValue::Int(505)).unwrap();
        let w = f.handle().lock().unwrap().written.last().unwrap().clone();
        assert_eq!(&w[..10], &[0x11, 0x01, 9, 0x6A, 0x00, 0x01, 0xF9, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn extended_report_rate() {
        let (mut m, f) = ext_mouse(vec![
            resp(1, 9, 5, &[0, 0x03, 0x20]),
            resp(1, 12, 2, &[3]),
            resp(1, 12, 3, &[]),
        ]);
        let set = m.settings();
        let rr = set.iter().find(|x| x.key == "report_rate").unwrap();
        assert_eq!(rr.value, SettingValue::Choice("1000 Hz".into()));
        assert_eq!(rr.options, SettingOptions::Choices(vec!["1000 Hz".into(), "500 Hz".into(), "250 Hz".into(), "125 Hz".into()]));
        m.apply_setting("report_rate", &SettingValue::Choice("500 Hz".into())).unwrap();
        let w = f.handle().lock().unwrap().written.last().unwrap().clone();
        assert_eq!(&w[..5], &[0x11, 0x01, 12, 0x3A, 2]);
        assert!(m.apply_setting("report_rate", &SettingValue::Choice("8000 Hz".into())).is_err(), "no está en la lista");
    }

    #[test]
    fn reads_battery_and_dpi_range() {
        let (mut m, _f) = mouse(
            vec![resp(1, 6, 1, &[73]), resp(1, 7, 2, &[0, 0x06, 0x40]), resp(1, 8, 1, &[1])],
            vec![],
        );
        let s = m.sensors();
        assert_eq!(s[0].value, Some(73.0));
        let set = m.settings();
        let dpi = set.iter().find(|x| x.key == "dpi").unwrap();
        assert_eq!(dpi.value, SettingValue::Int(1600));
        assert_eq!(dpi.options, SettingOptions::Range { min: 100, max: 25600, step: 50 });
        let rr = set.iter().find(|x| x.key == "report_rate").unwrap();
        assert_eq!(rr.value, SettingValue::Choice("1000 Hz".into()));
    }

    #[test]
    fn says_when_it_is_charging() {
        for (state, charging) in [(0, false), (1, true), (2, true), (3, true), (4, true), (5, false)] {
            let (mut m, _f) = mouse(vec![resp(1, 6, 1, &[40, 4, state])], vec![]);
            assert_eq!(Charge::from_sensors(&m.sensors()), Some(Charge::new(40, charging)), "estado {state}");
        }
    }

    /// Respuestas de un ratón con solo batería, leída una vez.
    fn only_battery(index: u8, pct: u8, state: u8, sw: u8) -> Vec<Vec<u8>> {
        let mut out = vec![resp(index, 0, 0, &[6])];
        out.extend((0..4).map(|_| resp(index, 0, 0, &[0])));
        out.push(resp(index, 6, 1, &[pct, 4, state]));
        out.iter_mut().for_each(|r| r[3] = (r[3] & 0xF0) | sw);
        out
    }

    #[test]
    fn follows_the_mouse_to_the_cable_and_back() {
        let (air, wire) = (FakeTransport::default(), FakeTransport::default());
        air.handle().lock().unwrap().responses.extend(only_battery(1, 30, 0, 0x0A));
        wire.handle().lock().unwrap().responses.extend(only_battery(0xFF, 31, 1, 0x0A));
        let w = wire.clone();
        let mut m = LogiMouse::new(Box::new(air.clone()), Box::new(Procs(vec![]))).or_wired(Box::new(move || Some(HidppDevice::new(Box::new(w.clone()), 0xFF))));
        assert_eq!(Charge::from_sensors(&m.sensors()), Some(Charge::new(30, false)));
        assert_eq!(Charge::from_sensors(&m.sensors()), Some(Charge::new(31, true)), "ahora contesta por el cable");
        assert_eq!(m.status(), DeviceStatus::Ok);
        air.handle().lock().unwrap().responses.extend(only_battery(1, 90, 0, 0x0B));
        assert_eq!(Charge::from_sensors(&m.sensors()), Some(Charge::new(90, false)), "y de vuelta por el receptor");
    }

    /// Al dormirse deja de contestar: ni se pierde la batería ni parece desenchufado por un silencio suelto.
    #[test]
    fn a_sleeping_mouse_keeps_its_battery() {
        let (mut m, f) = mouse(vec![resp(1, 6, 1, &[53, 4, 0])], vec![]);
        let read = |m: &mut LogiMouse| (Charge::from_sensors(&m.sensors()), m.status());
        let known = Some(Charge::new(53, false));
        assert_eq!(read(&mut m), (known, DeviceStatus::Ok));
        assert_eq!(read(&mut m), (known, DeviceStatus::Ok), "un silencio no cuenta");
        assert_eq!(read(&mut m), (known, DeviceStatus::Ok));
        for _ in 0..5 {
            assert_eq!(read(&mut m), (known, DeviceStatus::Disconnected), "dormido, con lo último que se supo");
        }
        // Se mueve: contesta a la llamada y luego da la batería nueva.
        let mut now = resp(1, 6, 1, &[52, 4, 0]);
        now[3] = (now[3] & 0xF0) | 0x0B;
        f.handle().lock().unwrap().responses.extend([resp(1, 0, 1, &[4, 5]), now]);
        assert_eq!(read(&mut m), (Some(Charge::new(52, false)), DeviceStatus::Ok));
    }

    #[test]
    fn a_sleeping_mouse_keeps_its_settings_without_asking() {
        let (mut m, f) = mouse(vec![resp(1, 7, 2, &[0, 0x06, 0x40]), resp(1, 8, 1, &[1]), resp(1, 6, 1, &[53, 4, 0])], vec![]);
        let known = m.settings();
        assert_eq!(known.len(), 2);
        m.sensors();
        m.sensors();
        let before = f.handle().lock().unwrap().written.len();
        assert_eq!(m.settings(), known);
        assert_eq!(f.handle().lock().unwrap().written.len(), before, "preguntar a uno dormido frena las luces");
    }

    #[test]
    fn the_battery_is_asked_now_and_then() {
        let (m, f) = mouse(vec![resp(1, 6, 1, &[53, 4, 0])], vec![]);
        let mut m = m.ask_every(Duration::from_secs(60));
        let before = f.handle().lock().unwrap().written.len();
        for _ in 0..5 {
            assert_eq!(Charge::from_sensors(&m.sensors()), Some(Charge::new(53, false)));
        }
        assert_eq!(f.handle().lock().unwrap().written.len(), before + 1);
    }

    #[test]
    fn sets_dpi_big_endian() {
        let (mut m, f) = mouse(vec![resp(1, 7, 3, &[0, 0x06, 0x40])], vec![]);
        m.apply_setting("dpi", &SettingValue::Int(1600)).unwrap();
        let w = f.handle().lock().unwrap().written.last().unwrap().clone();
        assert_eq!(&w[..7], &[0x11, 0x01, 7, 0x3A, 0x00, 0x06, 0x40]);
    }

    #[test]
    fn dpi_out_of_range_rejected() {
        let (mut m, f) = mouse(vec![], vec![]);
        let before = f.handle().lock().unwrap().written.len();
        assert!(m.apply_setting("dpi", &SettingValue::Int(30000)).is_err());
        assert!(m.apply_setting("dpi", &SettingValue::Int(1625)).is_err(), "no es múltiplo de 50");
        assert_eq!(f.handle().lock().unwrap().written.len(), before);
    }

    #[test]
    fn sets_report_rate() {
        let (mut m, f) = mouse(vec![resp(1, 8, 2, &[])], vec![]);
        m.apply_setting("report_rate", &SettingValue::Choice("500 Hz".into())).unwrap();
        let w = f.handle().lock().unwrap().written.last().unwrap().clone();
        assert_eq!(&w[..5], &[0x11, 0x01, 8, 0x2A, 2]);
    }

    #[test]
    fn blocked_when_ghub_running() {
        let (mut m, f) = mouse(vec![], vec!["lghub_agent.exe"]);
        let before = f.handle().lock().unwrap().written.len();
        assert!(m.apply_setting("dpi", &SettingValue::Int(800)).is_err());
        assert_eq!(f.handle().lock().unwrap().written.len(), before);
        assert_eq!(m.status(), DeviceStatus::Blocked("Logitech G HUB"));
    }

    #[test]
    fn off_at_start_shows_disconnected_then_recovers() {
        let fake = FakeTransport::default();
        let mut m = LogiMouse::new(Box::new(fake.clone()), Box::new(Procs(vec![])));
        assert_eq!(m.sensors()[0].value, None);
        assert_eq!(m.status(), DeviceStatus::Disconnected);
        {
            let h = fake.handle();
            let mut s = h.lock().unwrap();
            // Al encenderse contesta primero a la llamada.
            s.responses.push_back(resp(1, 0, 1, &[4, 5]));
            for mut r in [resp(1, 0, 0, &[6]), resp(1, 0, 0, &[0]), resp(1, 0, 0, &[0]), resp(1, 0, 0, &[0]), resp(1, 0, 0, &[0]), resp(1, 6, 1, &[55])] {
                r[3] = (r[3] & 0xF0) | 0x0B; // tras el plazo vencido el software id pasa a 0x0B
                s.responses.push_back(r);
            }
        }
        assert_eq!(m.sensors()[0].value, Some(55.0));
        assert_eq!(m.status(), DeviceStatus::Ok);
    }

    #[test]
    fn timeout_marks_disconnected() {
        let (mut m, _f) = mouse(vec![], vec![]);
        let s = m.sensors();
        assert_eq!(s[0].value, None);
        assert_eq!(m.status(), DeviceStatus::Disconnected);
    }
}
