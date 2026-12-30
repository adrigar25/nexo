//! Últimos valores de cada medida, para las gráficas de rendimiento.

use std::collections::{BTreeMap, VecDeque};

pub struct History {
    len: usize,
    series: BTreeMap<String, VecDeque<f32>>,
    last: Option<std::time::Instant>,
}

impl History {
    pub fn new(len: usize) -> History {
        History { len, series: BTreeMap::new(), last: None }
    }

    /// Añade una muestra; sin valor no se añade nada.
    pub fn push(&mut self, key: &str, v: Option<f32>) {
        let Some(v) = v else { return };
        let s = self.series.entry(key.to_string()).or_default();
        s.push_back(v);
        while s.len() > self.len {
            s.pop_front();
        }
    }

    /// ¿Toca guardar muestra? Como mucho una cada ~1 s, para que 60 muestras sean un minuto.
    pub fn due(&mut self, now: std::time::Instant) -> bool {
        if self.last.is_some_and(|l| now.duration_since(l) < std::time::Duration::from_millis(900)) {
            return false;
        }
        self.last = Some(now);
        true
    }

    pub fn get(&self, key: &str) -> Vec<f32> {
        self.series.get(key).map(|s| s.iter().copied().collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_sample_per_second_at_most() {
        let mut h = History::new(60);
        let t0 = std::time::Instant::now();
        assert!(h.due(t0));
        assert!(!h.due(t0 + std::time::Duration::from_millis(50)), "una foto tras un cambio no cuenta");
        assert!(h.due(t0 + std::time::Duration::from_millis(950)));
    }

    #[test]
    fn keeps_only_the_last_samples_in_order() {
        let mut h = History::new(3);
        for v in [1.0, 2.0, 3.0, 4.0] {
            h.push("cpu", Some(v));
        }
        h.push("cpu", None);
        assert_eq!(h.get("cpu"), vec![2.0, 3.0, 4.0]);
        assert!(h.get("otra").is_empty());
    }
}
