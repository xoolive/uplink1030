//! A recording served like an SDR, in real time, with its failures: a development
//! aid for reconnections and lost samples (`--features simulate`).
//! `simulate:///path/to/iq.raw.zst?drop=5&fail=2&loss=0.01`
use super::{convert, parse_rate, sample_bytes, Source, SourceError, CHUNK_SAMPLES};
use num_complex::Complex32;
use std::{
    io::Read,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use tokio::time::{sleep_until, Instant};

#[derive(Debug)]
pub struct Device {
    file: Source,
    /// Seconds of reception before the device is lost.
    drop: f64,
    /// Failed attempts to open it, at first and after each loss.
    fail: u32,
    failed: AtomicU32,
    /// Share of the samples lost on the way.
    loss: f64,
}

impl Device {
    pub fn parse(spec: &str) -> Result<(Self, u32, u32), SourceError> {
        let rest = spec.trim_start_matches("simulate://");
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let mut file: Source = path.parse()?;
        let mut device = (f64::INFINITY, 0, 0.);
        for param in query.split('&').filter(|param| !param.is_empty()) {
            match param.split_once('=').ok_or("option without a value")? {
                ("rate", v) => file.sample_rate = parse_rate(v)?,
                ("freq", v) => file.center_frequency = parse_rate(v)?,
                ("drop", v) => device.0 = v.parse()?,
                ("fail", v) => device.1 = v.parse()?,
                ("loss", v) => device.2 = v.parse()?,
                (key, _) => return Err(format!("unknown simulate option '{key}'").into()),
            }
        }
        let (rate, freq) = (file.sample_rate, file.center_frequency);
        let (drop, fail, loss) = device;
        let device = Self {
            file,
            drop,
            fail,
            failed: AtomicU32::new(0),
            loss,
        };
        Ok((device, rate, freq))
    }

    pub async fn run(
        &self,
        source: &Source,
        callback: &mut impl FnMut(Vec<Complex32>) -> Result<bool, SourceError>,
    ) -> Result<(), SourceError> {
        if self.failed.fetch_add(1, Ordering::Relaxed) < self.fail {
            return Err("simulated device not found".into());
        }
        self.failed.store(0, Ordering::Relaxed);
        let path = self.file.file_path().ok_or("simulate needs a file")?;
        let file = std::fs::File::open(path)?;
        let mut reader: Box<dyn Read> = if path.to_ascii_lowercase().ends_with(".zst") {
            Box::new(zstd::stream::read::Decoder::new(file)?)
        } else {
            Box::new(std::io::BufReader::new(file))
        };
        let mut bytes = vec![0; CHUNK_SAMPLES * sample_bytes(self.file.format)];
        let start = Instant::now();
        let mut lost = 0.;
        for n in 1.. {
            let seconds = n as f64 * CHUNK_SAMPLES as f64 / source.sample_rate as f64;
            sleep_until(start + Duration::from_secs_f64(seconds)).await;
            reader.read_exact(&mut bytes)?;
            lost += self.loss;
            if lost >= 1. {
                lost -= 1.;
            } else if !callback(convert(&bytes, self.file.format)?)? {
                return Ok(());
            }
            if seconds >= self.drop {
                break;
            }
        }
        Err("simulated device unplugged".into())
    }
}
