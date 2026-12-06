//! Swift bindings (UniFFI) for uplink1030: a receiver owning an Airspy,
//! decoding 1030 MHz interrogations on a thread of its own. The events come
//! back as the JSON lines the `uplink1030` CLI writes, through a listener
//! the application implements.

uniffi::setup_scaffolding!();

use std::str::FromStr;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use desperado::dsp::spectrum::SpectrumTap;
use desperado::{DeviceConfig, Gain, GainElement, GainElementName, IqAsyncSource};
use futures::StreamExt;
use rs1030::stream::{Options, Stream, UPLINK_HZ};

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

/// What a receiver reports, from its own thread.
#[uniffi::export(with_foreign)]
pub trait UplinkListener: Send + Sync {
    /// One decoded interrogation, the JSON line `uplink1030` writes.
    fn on_message(&self, json: String);
    /// Something failed; the receiver goes on when it can.
    fn on_error(&self, message: String);
    /// A line of the captured band's spectrum (power, dB), while asked for.
    fn on_spectrum(&self, center_mhz: f64, sample_rate: u32, power_db: Vec<f32>);
    /// The device was lost, or the receiver stopped.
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
        let stream = Stream::new(settings.sample_rate, settings.center_hz, Options::default())
            .map_err(UplinkReceiverError::Refused)?;
        let uri = tuned(&settings.device, settings.center_hz, settings.sample_rate);
        let device =
            DeviceConfig::from_str(&uri).map_err(|e| UplinkReceiverError::Source(e.to_string()))?;
        let messages = Arc::new(Mutex::new(0));
        let (commands, inbox) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker = Worker {
            stream,
            listener,
            messages: messages.clone(),
            spectrum: None,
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
        let (reply, answer) = mpsc::channel();
        self.send(Command::Gain(gain.into(), reply))?;
        answer
            .recv()
            .map_err(|_| UplinkReceiverError::Stopped)?
            .map_err(UplinkReceiverError::Refused)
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
        loop {
            loop {
                match inbox.try_recv() {
                    Ok(Command::Stop) | Err(TryRecvError::Disconnected) => {
                        self.listener.on_stopped();
                        return;
                    }
                    Ok(Command::Gain(gain, reply)) => {
                        let _ = reply.send(source.set_gain(gain).map_err(|e| e.to_string()));
                    }
                    Ok(Command::Spectrum(settings)) => {
                        self.spectrum = settings.map(|(size, lines)| SpectrumTap::new(size, lines));
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }
            let mut samples = match runtime.block_on(source.next()) {
                Some(Ok(samples)) => samples,
                Some(Err(e)) => {
                    self.listener.on_error(e.to_string());
                    self.listener.on_stopped();
                    return;
                }
                None => {
                    self.listener.on_stopped();
                    return;
                }
            };
            // The chunk's last sample arrived now: earlier ones by their
            // distance to it (the device's clock, not the host's, between).
            let arrival = now();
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
                match self
                    .stream
                    .event(r, timestamp)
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
        }
    }
}
