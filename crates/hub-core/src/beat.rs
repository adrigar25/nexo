//! Compás de un aparato que se anima solo (el teclado Ozone): el usuario pulsa cada vez que llega
//! a su punto álgido y de ahí salen cuánto dura su ciclo y por dónde va.

/// Pulsaciones que hacen falta para calcular un ritmo desde cero.
pub const TAPS: usize = 4;
/// Ciclos de confianza de un ritmo ya guardado: unas pocas pulsaciones nuevas no lo empeoran.
const KNOWN_SPAN: i64 = 20;

#[derive(Debug, Clone, Default)]
pub struct Beat {
    period: Option<f64>,
    /// Ciclos que abarcaba el mejor cálculo hasta ahora.
    span: i64,
    /// Momento de cada pulsación y número de ciclo al que corresponde.
    taps: Vec<(f64, i64)>,
}

impl Beat {
    pub fn known(period: Option<f64>) -> Beat {
        Beat { period, span: if period.is_some() { KNOWN_SPAN } else { 0 }, taps: vec![] }
    }

    /// Pulsaciones que faltan para tener ritmo.
    pub fn missing(&self) -> usize {
        if self.period.is_some() { 0 } else { TAPS - self.taps.len().min(TAPS) }
    }

    /// Apunta una pulsación en el segundo `t`. Devuelve (duración del ciclo, último punto álgido).
    pub fn tap(&mut self, t: f64) -> Option<(f64, f64)> {
        match (self.taps.last().copied(), self.period) {
            (None, _) => self.taps.push((t, 0)),
            (Some((last, _)), _) if t - last < 0.4 => {} // Doble clic.
            (Some((last, n)), None) => {
                let mean = if n > 0 { (last - self.taps[0].0) / n as f64 } else { t - last };
                if ((t - last) / mean - 1.0).abs() > 0.4 {
                    // Se ha saltado un ciclo o ha empezado de nuevo.
                    self.taps = vec![(t, 0)];
                } else {
                    self.taps.push((t, n + 1));
                }
            }
            (Some((last, n)), Some(p)) => {
                let cycles = (t - self.peak(p)) / p;
                if (cycles - cycles.round()).abs() > 0.3 {
                    // El teclado ha vuelto a empezar: vale el ritmo, no el sitio.
                    self.taps = vec![(t, 0)];
                } else {
                    self.taps.push((t, n + (((t - last) / p).round() as i64).max(1)));
                }
            }
        }
        let span = self.taps.last().map_or(0, |l| l.1);
        if self.taps.len() >= TAPS && span >= self.span {
            self.period = Some(self.slope());
            self.span = span;
        }
        self.period.map(|p| (p, self.peak(p)))
    }

    /// Recta que mejor pasa por las pulsaciones: reparte el error de cada una.
    fn slope(&self) -> f64 {
        let k = self.taps.len() as f64;
        let (mt, mn) = (self.taps.iter().map(|x| x.0).sum::<f64>() / k, self.taps.iter().map(|x| x.1 as f64).sum::<f64>() / k);
        let (mut a, mut b) = (0.0, 0.0);
        for (t, n) in &self.taps {
            a += (t - mt) * (*n as f64 - mn);
            b += (*n as f64 - mn).powi(2);
        }
        a / b
    }

    /// Punto álgido de la última pulsación, promediado con las últimas.
    fn peak(&self, p: f64) -> f64 {
        let Some((_, n)) = self.taps.last() else { return 0.0 };
        let recent = &self.taps[self.taps.len().saturating_sub(4)..];
        recent.iter().map(|(t, k)| t + (n - k) as f64 * p).sum::<f64>() / recent.len() as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Error de la mano en cada pulsación, en segundos.
    const HAND: [f64; 8] = [0.05, -0.04, 0.03, -0.06, 0.02, 0.05, -0.03, -0.02];

    #[test]
    fn a_few_taps_give_the_pace_and_the_moment() {
        let mut b = Beat::default();
        assert_eq!(b.missing(), 4);
        for i in 0..3 {
            assert_eq!(b.tap(100.0 + 3.7 * i as f64 + HAND[i]), None);
        }
        let (p, peak) = b.tap(100.0 + 3.7 * 3.0 + HAND[3]).unwrap();
        assert!((p - 3.7).abs() < 0.06, "{p}");
        assert!((peak - 111.1).abs() < 0.06, "{peak}");
        assert_eq!(b.missing(), 0);
    }

    #[test]
    fn a_tap_minutes_later_makes_it_much_finer() {
        let mut b = Beat::default();
        for i in 0..8 {
            b.tap(3.7 * i as f64 + HAND[i]);
        }
        let (p, _) = b.tap(3.7 * 50.0 + 0.05).unwrap();
        let (p, _) = (p, b.tap(3.7 * 300.0 - 0.05).unwrap());
        assert!((b.period.unwrap() - 3.7).abs() < 0.002, "antes {p}, ahora {:?}", b.period);
    }

    #[test]
    fn if_the_keyboard_starts_over_one_tap_is_enough() {
        let mut b = Beat::known(Some(3.7));
        assert_eq!(b.tap(50.0), Some((3.7, 50.0)), "ritmo guardado: basta una");
        b.tap(53.7);
        assert_eq!(b.tap(59.3), Some((3.7, 59.3)), "medio ciclo fuera: el sitio es el nuevo");
    }

    #[test]
    fn a_double_click_or_a_skipped_cycle_does_not_spoil_it() {
        let mut b = Beat::default();
        b.tap(0.0);
        b.tap(0.1);
        b.tap(4.0);
        b.tap(12.0); // Se saltó uno: vuelve a empezar.
        assert_eq!(b.missing(), 3);
    }
}
