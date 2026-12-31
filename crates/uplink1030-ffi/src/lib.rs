//! Swift bindings (UniFFI) for uplink1030: a receiver owning an Airspy,
//! decoding 1030 MHz interrogations on a thread of its own. The events come
//! back as the JSON lines the `uplink1030` CLI writes, through a listener
//! the application implements.

uniffi::setup_scaffolding!();

use std::str::FromStr;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use desperado::dsp::spectrum::SpectrumTap;
use desperado::{DeviceConfig, Gain, GainElement, GainElementName, IqAsyncSource};
use futures::StreamExt;
use rs1030::quality::{Quality, Report};
use rs1030::stream::{Options, Stream, AIRSPY_P6_MIN_AMPLITUDE, P6_MIN_AMPLITUDE, UPLINK_HZ};

/// A device which sends nothing for this long is lost.
const STALL: Duration = Duration::from_secs(5);
/// Commands are read at least this often, samples or not.
const POLL: Duration = Duration::from_millis(100);
/// Closing the device is not waited for longer.
const CLOSE: Duration = Duration::from_secs(2);

/// The lowest I/Q rate the decoder takes (8 MS/s: an Airspy at 10 MS/s,
/// the Mini included though it lists 3 and 6 MS/s only).
#[uniffi::export]
pub fn uplink_min_rate() -> u32 {
    rs1030::MIN_UPLINK_SAMPLE_RATE_HZ
}

/// The uplink carrier, Hz.
#[uniffi::export]
pub fn uplink_frequency() -> u32 {
    UPLINK_HZ
}

/// Tuner gain.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum UplinkGain {
    /// The device's automatic gain.
    Auto,
    /// One value, dB.
    Manual { db: f64 },
    /// Airspy's stages, dB: LNA, mixer, VGA.
    Stages { lna: f64, mixer: f64, vga: f64 },
}

impl From<UplinkGain> for Gain {
    fn from(gain: UplinkGain) -> Self {
        let element = |name, value_db| GainElement { name, value_db };
        match gain {
            UplinkGain::Auto => Self::Auto,
            UplinkGain::Manual { db } => Self::Manual(db),
            UplinkGain::Stages { lna, mixer, vga } => Self::Elements(vec![
                element(GainElementName::Lna, lna),
                element(GainElementName::Mix, mixer),
                element(GainElementName::Vga, vga),
            ]),
        }
    }
}

/// How well the device receives, over the last ten seconds of signal except
/// where noted.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct UplinkReception {
    pub sample_rate: u32,
    /// Median level between interrogations, dB, on the scale of `rssi`.
    pub noise_db: Option<f64>,
    /// Levels of the messages; none without messages.
    pub levels: Option<UplinkLevels>,
    /// Share of saturated samples (0..1): lower the gain when not zero. An
    /// Airspy's tuner may saturate before its converter: zero does not exclude it.
    pub saturated: f64,
    /// Computing time over signal time: near 1, samples get lost.
    pub load: f64,
    /// Seconds of signal lost since the receiver started.
    pub lost_seconds: f64,
    /// Share of the samples lost lately (0..1).
    pub lost: f64,
}

/// First decile, median and last decile of the message levels, dB.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct UplinkLevels {
    pub low_db: f64,
    pub median_db: f64,
    pub high_db: f64,
}

impl UplinkReception {
    fn new(report: Report, noise_db: Option<f64>) -> Self {
        let (lost_seconds, lost) = report.lost.unwrap_or_default();
        Self {
            sample_rate: report.sample_rate as u32,
            noise_db,
            levels: report
                .levels
                .map(|[low_db, median_db, high_db]| UplinkLevels {
                    low_db,
                    median_db,
                    high_db,
                }),
            saturated: report.clipped,
            load: report.load,
            lost_seconds,
            lost,
        }
    }
}

/// What a receiver reports, from its own thread.
#[uniffi::export(with_foreign)]
pub trait UplinkListener: Send + Sync {
    /// One decoded interrogation, the JSON line `uplink1030` writes.
    fn on_message(&self, json: String);
    /// Something failed; the receiver goes on when it can.
    fn on_error(&self, message: String);
    /// A line of the captured band's spectrum (power, dB), while asked for.
    fn on_spectrum(&self, center_mhz: f64, sample_rate: u32, power_db: Vec<f32>);
    /// How well the device receives, about every second.
    fn on_reception(&self, reception: UplinkReception);
    /// The device was lost (silent for 5 s included, after `on_error`), or the
    /// receiver stopped.
    fn on_stopped(&self);
}

/// Why a receiver call failed.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum UplinkReceiverError {
    /// The device could not be opened (busy, unplugged, unknown URI…).
    #[error("{0}")]
    Source(String),
    /// Refused: a rate too low, a channel outside the band…
    #[error("{0}")]
    Refused(String),
    #[error("the receiver has stopped")]
    Stopped,
}

/// The device (`airspy://…`, with its gain settings); the receiver adds the
/// frequency and the rate.
#[derive(Debug, Clone, uniffi::Record)]
pub struct UplinkSettings {
    pub device: String,
    pub sample_rate: u32,
    /// Usually 1030 MHz itself; the channel is brought to baseband.
    pub center_hz: u32,
}

enum Command {
    Gain(Gain, Sender<Result<(), String>>),
    BiasTee(bool, Sender<Result<(), String>>),
    Spectrum(Option<(usize, f64)>),
    Stop,
}

/// Decodes 1030 MHz from a device, on a thread of its own.
#[derive(uniffi::Object)]
pub struct UplinkReceiver {
    commands: Mutex<Option<Sender<Command>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    messages: Arc<Mutex<u64>>,
}

/// The device URI with the receiver's tuning, any given before replaced.
fn tuned(uri: &str, center_hz: u32, sample_rate: u32) -> String {
    let (base, query) = uri.split_once('?').unwrap_or((uri, ""));
    let mut params = vec![format!("freq={center_hz}"), format!("rate={sample_rate}")];
    params.extend(
        query
            .split('&')
            .filter(|p| {
                let key = p.split('=').next().unwrap_or("");
                !p.is_empty() && !matches!(key, "freq" | "frequency" | "rate" | "sample_rate")
            })
            .map(String::from),
    );
    format!("{base}?{}", params.join("&"))
}

#[uniffi::export]
impl UplinkReceiver {
    /// Opens the device and starts decoding.
    #[uniffi::constructor]
    pub fn start(
        settings: UplinkSettings,
        listener: Arc<dyn UplinkListener>,
    ) -> Result<Arc<Self>, UplinkReceiverError> {
        let uri = tuned(&settings.device, settings.center_hz, settings.sample_rate);
        let device =
            DeviceConfig::from_str(&uri).map_err(|e| UplinkReceiverError::Source(e.to_string()))?;
        let p6_min_amplitude = if matches!(device, DeviceConfig::Airspy(_)) {
            AIRSPY_P6_MIN_AMPLITUDE
        } else {
            P6_MIN_AMPLITUDE
        };
        let options = Options {
            p6_min_amplitude,
            ..Options::default()
        };
        let stream = Stream::new(settings.sample_rate, settings.center_hz, options)
            .map_err(UplinkReceiverError::Refused)?;
        let messages = Arc::new(Mutex::new(0));
        let (commands, inbox) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker = Worker {
            stream,
            listener,
            messages: messages.clone(),
            spectrum: None,
            quality: Quality::new(settings.sample_rate, true),
            sample_rate: settings.sample_rate,
            center_mhz: settings.center_hz as f64 / 1e6,
        };
        let handle = std::thread::Builder::new()
            .name("uplink1030-receiver".into())
            .spawn(move || {
                let opened = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())
                    .and_then(|runtime| {
                        runtime
                            .block_on(IqAsyncSource::from_device_config(&device))
                            .map(|source| (runtime, source))
                            .map_err(|e| e.to_string())
                    });
                match opened {
                    Ok((runtime, source)) => {
                        let _ = ready_tx.send(Ok(()));
                        worker.run(runtime, source, inbox);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| UplinkReceiverError::Source(e.to_string()))?;
        ready_rx
            .recv()
            .map_err(|_| UplinkReceiverError::Source("the receiver ended while opening".into()))?
            .map_err(UplinkReceiverError::Source)?;
        Ok(Arc::new(Self {
            commands: Mutex::new(Some(commands)),
            worker: Mutex::new(Some(handle)),
            messages,
        }))
    }

    /// Applied without interrupting the samples.
    pub fn set_gain(&self, gain: UplinkGain) -> Result<(), UplinkReceiverError> {
        self.ask(|reply| Command::Gain(gain.into(), reply))
    }

    /// Powers what is on the antenna connector (an external LNA) or not, without
    /// interrupting the samples. Off unless `device` says `bias_tee=1`, and turned
    /// off when the receiver stops.
    pub fn set_bias_tee(&self, on: bool) -> Result<(), UplinkReceiverError> {
        self.ask(|reply| Command::BiasTee(on, reply))
    }

    /// The captured band's spectrum through `on_spectrum`: `size` points,
    /// `lines_per_second`; `stop_spectrum` when hidden.
    pub fn start_spectrum(
        &self,
        size: u32,
        lines_per_second: f64,
    ) -> Result<(), UplinkReceiverError> {
        self.send(Command::Spectrum(Some((size as usize, lines_per_second))))
    }

    pub fn stop_spectrum(&self) -> Result<(), UplinkReceiverError> {
        self.send(Command::Spectrum(None))
    }

    /// Interrogations decoded so far.
    pub fn messages(&self) -> u64 {
        self.messages.lock().map(|m| *m).unwrap_or(0)
    }

    /// Stops and waits for the thread (`on_stopped` called, device freed).
    pub fn stop(&self) {
        if let Some(commands) = self.commands.lock().ok().and_then(|mut c| c.take()) {
            let _ = commands.send(Command::Stop);
        }
        if let Some(worker) = self.worker.lock().ok().and_then(|mut w| w.take()) {
            let _ = worker.join();
        }
    }
}

impl UplinkReceiver {
    /// Sends a command and waits for the device's answer.
    fn ask(
        &self,
        command: impl FnOnce(Sender<Result<(), String>>) -> Command,
    ) -> Result<(), UplinkReceiverError> {
        let (reply, answer) = mpsc::channel();
        self.send(command(reply))?;
        answer
            .recv()
            .map_err(|_| UplinkReceiverError::Stopped)?
            .map_err(UplinkReceiverError::Refused)
    }
    fn send(&self, command: Command) -> Result<(), UplinkReceiverError> {
        let guard = self
            .commands
            .lock()
            .map_err(|_| UplinkReceiverError::Stopped)?;
        guard
            .as_ref()
            .ok_or(UplinkReceiverError::Stopped)?
            .send(command)
            .map_err(|_| UplinkReceiverError::Stopped)
    }
}

impl Drop for UplinkReceiver {
    fn drop(&mut self) {
        self.stop();
    }
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64())
}

struct Worker {
    stream: Stream,
    listener: Arc<dyn UplinkListener>,
    messages: Arc<Mutex<u64>>,
    spectrum: Option<SpectrumTap>,
    quality: Quality,
    sample_rate: u32,
    center_mhz: f64,
}

impl Worker {
    fn run(
        mut self,
        runtime: tokio::runtime::Runtime,
        mut source: IqAsyncSource,
        inbox: Receiver<Command>,
    ) {
        self.receive(&runtime, &mut source, inbox);
        // Closed before `on_stopped`: the bias tee is off and the device free, even
        // if the application ends at once.
        let _ = runtime.block_on(async { tokio::time::timeout(CLOSE, source.stop()).await });
        drop(source);
        runtime.shutdown_background();
        self.listener.on_stopped();
    }

    /// Until told to stop, or the device is lost.
    fn receive(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        source: &mut IqAsyncSource,
        inbox: Receiver<Command>,
    ) {
        let mut last = Instant::now();
        loop {
            loop {
                match inbox.try_recv() {
                    Ok(Command::Stop) | Err(TryRecvError::Disconnected) => return,
                    Ok(Command::Gain(gain, reply)) => {
                        let _ = reply.send(source.set_gain(gain).map_err(|e| e.to_string()));
                    }
                    Ok(Command::BiasTee(on, reply)) => {
                        let _ = reply.send(source.set_bias_tee(on).map_err(|e| e.to_string()));
                    }
                    Ok(Command::Spectrum(settings)) => {
                        self.spectrum = settings.map(|(size, lines)| SpectrumTap::new(size, lines));
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }
            let next = async { tokio::time::timeout(POLL, source.next()).await };
            let mut samples = match runtime.block_on(next) {
                Err(_) if last.elapsed() < STALL => continue,
                Err(_) => {
                    self.listener
                        .on_error(format!("no samples for {} s", STALL.as_secs()));
                    return;
                }
                Ok(Some(Ok(samples))) => samples,
                Ok(Some(Err(e))) => {
                    self.listener.on_error(e.to_string());
                    return;
                }
                Ok(None) => return,
            };
            // The chunk's last sample arrived now: earlier ones by their
            // distance to it (the device's clock, not the host's, between).
            let arrival = now();
            last = Instant::now();
            self.quality.record(&samples, last);
            if let Some(line) = self
                .spectrum
                .as_mut()
                .and_then(|tap| tap.feed(&samples, self.sample_rate, self.center_mhz))
            {
                self.listener
                    .on_spectrum(line.center_mhz, line.sample_rate, line.power_db);
            }
            let recovered = self.stream.push(&mut samples);
            let end = self.stream.decoded_samples();
            let rate = self.stream.decode_rate() as f64;
            for r in &recovered {
                let timestamp = arrival - end.saturating_sub(r.detection.p6_sample) as f64 / rate;
                let event = self.stream.event(r, timestamp);
                if let Some(rssi) = event
                    .as_ref()
                    .ok()
                    .and_then(|event| event["metadata"][0]["rssi"].as_f64())
                {
                    self.quality.level(rssi);
                }
                match event
                    .and_then(|event| serde_json::to_string(&event).map_err(|e| e.to_string()))
                {
                    Ok(json) => self.listener.on_message(json),
                    Err(e) => self.listener.on_error(format!("serialisation failed: {e}")),
                }
            }
            if !recovered.is_empty() {
                if let Ok(mut messages) = self.messages.lock() {
                    *messages += recovered.len() as u64;
                }
            }
            if self.quality.busy(last.elapsed()) {
                if let Some(report) = self.quality.report() {
                    self.listener
                        .on_reception(UplinkReception::new(report, self.stream.noise()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[derive(Default)]
    struct Log {
        receptions: Mutex<Vec<UplinkReception>>,
        errors: Mutex<Vec<String>>,
        stopped: Mutex<u32>,
    }
    impl UplinkListener for Log {
        fn on_message(&self, _: String) {}
        fn on_error(&self, message: String) {
            self.errors.lock().unwrap().push(message);
        }
        fn on_spectrum(&self, _: f64, _: u32, _: Vec<f32>) {}
        fn on_reception(&self, reception: UplinkReception) {
            self.receptions.lock().unwrap().push(reception);
        }
        fn on_stopped(&self) {
            *self.stopped.lock().unwrap() += 1;
        }
    }

    /// A source which sends 1.2 s of saturated samples at 8 MS/s, then nothing
    /// although it stays open.
    fn receive(stop_after: Option<Duration>) -> (Arc<Log>, Duration) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (done, wait) = mpsc::channel::<()>();
        let serve = std::thread::spawn(move || {
            let mut socket = server.accept().unwrap().0;
            let _ = socket.write_all(&[255; 2 * 9_600_000]);
            let _ = wait.recv();
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let source = runtime
            .block_on(IqAsyncSource::from_tcp(
                "127.0.0.1",
                port,
                UPLINK_HZ,
                8_000_000,
                65_536,
                desperado::IqFormat::Cu8,
            ))
            .unwrap();
        let log = Arc::new(Log::default());
        let worker = Worker {
            stream: Stream::new(8_000_000, UPLINK_HZ, Options::default()).unwrap(),
            listener: log.clone(),
            messages: Arc::default(),
            spectrum: None,
            quality: Quality::new(8_000_000, true),
            sample_rate: 8_000_000,
            center_mhz: 1030.,
        };
        let (commands, inbox) = mpsc::channel();
        let start = Instant::now();
        let worker = std::thread::spawn(move || worker.run(runtime, source, inbox));
        if let Some(delay) = stop_after {
            std::thread::sleep(delay);
            commands.send(Command::Stop).unwrap();
        }
        worker.join().unwrap();
        let elapsed = start.elapsed();
        drop(done);
        serve.join().unwrap();
        (log, elapsed)
    }

    #[test]
    fn a_silent_device_is_lost_after_its_reception_was_reported() {
        let (log, elapsed) = receive(None);
        let receptions = log.receptions.lock().unwrap();
        assert_eq!(receptions.len(), 1, "one for each second of signal");
        assert_eq!(receptions[0].sample_rate, 8_000_000);
        assert_eq!(
            (receptions[0].saturated, &receptions[0].levels),
            (1., &None)
        );
        assert!(receptions[0].load > 0.);
        assert_eq!(*log.errors.lock().unwrap(), ["no samples for 5 s"]);
        assert_eq!(*log.stopped.lock().unwrap(), 1);
        assert!(elapsed >= STALL);
    }

    #[test]
    fn a_silent_device_stops_at_once_when_asked() {
        let (log, elapsed) = receive(Some(Duration::from_secs(2)));
        assert!(log.errors.lock().unwrap().is_empty());
        assert_eq!(*log.stopped.lock().unwrap(), 1);
        assert!(elapsed < Duration::from_secs(4), "{elapsed:?}");
    }
}
