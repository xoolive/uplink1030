//! How well a source receives: the figures to set a gain by.
use num_complex::Complex32;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// The I or Q amplitude from which a converter saturates.
pub const FULL_SCALE: f32 = 0.98;
/// The Airspy samples a real signal, then halved by its conversion to I/Q.
pub const AIRSPY_FULL_SCALE: f32 = 0.49;
/// Seconds of signal behind the levels, load and recent losses.
const WINDOW: usize = 10;
/// One sample in this many is checked for saturation.
const STRIDE: usize = 64;

/// One second of signal.
#[derive(Default)]
struct Second {
    samples: usize,
    checked: usize,
    clipped: usize,
    levels: Vec<f64>,
    busy: Duration,
    /// Samples missing since the connection, at best during this second.
    missing: Option<f64>,
}

/// Measures the samples of one connection.
pub struct Quality {
    rate: f64,
    full_scale: f32,
    live: bool,
    current: Second,
    seconds: VecDeque<Second>,
    /// Arrival of the first chunk, and the samples received after it.
    clock: Option<(Instant, f64)>,
}

/// Over the last ten seconds of signal, except where noted.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub sample_rate: f64,
    /// Message levels in dB: first decile, median, last decile.
    pub levels: Option<[f64; 3]>,
    /// Share of saturated samples.
    pub clipped: f64,
    /// Processing time over signal time: above 1, the decoder is too slow.
    pub load: f64,
    /// Seconds of signal lost since the connection, and the recent share.
    pub lost: Option<(f64, f64)>,
}

impl Quality {
    /// `live`: samples come at their rate, those which do not are lost.
    pub fn new(sample_rate: u32, full_scale: f32, live: bool) -> Self {
        Self {
            rate: sample_rate.into(),
            full_scale,
            live,
            current: Second::default(),
            seconds: VecDeque::new(),
            clock: None,
        }
    }
    /// Samples as they come from the source, before any filter.
    pub fn record(&mut self, chunk: &[Complex32], arrival: Instant) {
        let second = &mut self.current;
        second.samples += chunk.len();
        for s in chunk.iter().step_by(STRIDE) {
            second.checked += 1;
            second.clipped +=
                usize::from(s.re.abs() >= self.full_scale || s.im.abs() >= self.full_scale);
        }
        if !self.live || chunk.is_empty() {
            return;
        }
        let Some((start, received)) = &mut self.clock else {
            self.clock = Some((arrival, 0.));
            return;
        };
        *received += chunk.len() as f64;
        let missing = arrival.duration_since(*start).as_secs_f64() * self.rate - *received;
        if missing < 0. {
            // The first chunks had waited: samples cannot come before their time.
            *received += missing;
        }
        // Chunks which waited for the decoder look late: the best of a second counts.
        let missing = missing.max(0.);
        second.missing = Some(second.missing.map_or(missing, |m| m.min(missing)));
    }
    pub fn level(&mut self, rssi: f64) {
        self.current.levels.push(rssi);
    }
    /// Time spent on a chunk; true when it completes a second, with a new report.
    pub fn busy(&mut self, time: Duration) -> bool {
        self.current.busy += time;
        let complete = self.current.samples as f64 >= self.rate;
        if complete {
            // One more, to know what was missing before the window.
            if self.seconds.len() > WINDOW {
                self.seconds.pop_front();
            }
            self.seconds.push_back(std::mem::take(&mut self.current));
        }
        complete
    }
    /// None during the first second.
    pub fn report(&self) -> Option<Report> {
        let last = self.seconds.back()?;
        let window = || self.seconds.iter().rev().take(WINDOW);
        let sum = |f: fn(&Second) -> usize| window().map(f).sum::<usize>() as f64;
        let signal = sum(|s| s.samples) / self.rate;
        let mut levels: Vec<_> = window().flat_map(|s| s.levels.iter().copied()).collect();
        levels.sort_unstable_by(f64::total_cmp);
        let quantile = |p: f64| levels[((levels.len() - 1) as f64 * p).round() as usize];
        Some(Report {
            sample_rate: self.rate,
            levels: (!levels.is_empty()).then(|| [quantile(0.1), quantile(0.5), quantile(0.9)]),
            clipped: sum(|s| s.clipped) / sum(|s| s.checked).max(1.),
            load: window().map(|s| s.busy).sum::<Duration>().as_secs_f64() / signal,
            lost: last.missing.map(|missing| {
                let before = if self.seconds.len() > WINDOW {
                    self.seconds[0].missing.unwrap_or(0.)
                } else {
                    0.
                };
                let recent = (missing - before).max(0.) / self.rate;
                (missing / self.rate, recent / (signal + recent))
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chunks of 10 ms at 100 kS/s; `lost` tells which never come.
    fn receive(seconds: usize, lost: impl Fn(usize) -> bool) -> Quality {
        let mut quality = Quality::new(100_000, 0.98, true);
        let start = Instant::now();
        for n in 0..seconds * 100 {
            if lost(n) {
                continue;
            }
            let mut chunk = vec![Complex32::new(0.1, 0.1); 1000];
            chunk[..100].fill(Complex32::new(0., -1.));
            // The first chunk waited 50 ms, and every other one a little.
            let late = if n == 0 { 50 } else { n as u64 % 2 };
            quality.record(&chunk, start + Duration::from_millis(10 * n as u64 + late));
            quality.level(-30. + (n % 11) as f64);
            quality.busy(Duration::from_millis(4));
        }
        quality
    }

    #[test]
    fn a_complete_stream_loses_nothing() {
        assert_eq!(Quality::new(100_000, 0.98, true).report(), None);
        let report = receive(20, |_| false).report().unwrap();
        let (total, recent) = report.lost.unwrap();
        assert!(total < 0.002 && recent < 0.0002, "{total} {recent}");
        assert!((report.load - 0.4).abs() < 1e-6);
        // 2 of the 16 samples checked per chunk saturate.
        assert!((report.clipped - 0.125).abs() < 1e-6);
        assert_eq!(report.levels, Some([-29., -25., -21.]));
    }

    #[test]
    fn lost_samples_are_counted_in_total_and_lately() {
        // One second lost early, out of the last ten seconds: no recent loss.
        let (total, recent) = receive(30, |n| (500..600).contains(&n))
            .report()
            .unwrap()
            .lost
            .unwrap();
        assert!((total - 1.).abs() < 0.02, "{total}");
        assert!(recent < 0.001, "{recent}");
        let (total, recent) = receive(30, |n| n % 10 == 5).report().unwrap().lost.unwrap();
        assert!((total - 3.).abs() < 0.15, "{total}");
        assert!((recent - 0.1).abs() < 0.005, "{recent}");
    }
}
