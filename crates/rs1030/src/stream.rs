//! The receiving chain from I/Q to events: the 1030 MHz channel brought to
//! baseband and filtered, converted to the decoder's rate when needed, the
//! interrogations recovered, then written as the flat JSON events of the
//! `uplink1030` CLI.
use std::collections::HashSet;

use num_complex::Complex32;
use serde_json::{Map, Value};

use crate::dsp::{
    channel::ChannelFilter,
    receiver::{Receiver, Recovered},
    resample::RationalResampler,
    timing::{UplinkTiming, MIN_UPLINK_SAMPLE_RATE_HZ},
};

/// The uplink carrier.
pub const UPLINK_HZ: u32 = 1_030_000_000;

/// The default amplitude floor of P6: it suits the HackRF and recordings.
pub const P6_MIN_AMPLITUDE: f32 = 0.025;
/// The levels of an Airspy are lower: detection only relies on its noise.
pub const AIRSPY_P6_MIN_AMPLITUDE: f32 = 0.;

/// How the chain decodes; `Default` is the CLI's.
#[derive(Debug, Clone)]
pub struct Options {
    /// The decoder's rate: the input's when a multiple of 4 MS/s, else 8 MS/s.
    pub decode_rate: Option<u32>,
    /// The 1030 MHz channel's offset from the centre, Hz; from the centre
    /// frequency when not given.
    pub frequency_offset_hz: Option<f64>,
    /// The channel's low-pass cutoff, Hz.
    pub lowpass_hz: f64,
    /// Minimum mean DBPSK decision confidence (0..1).
    pub min_confidence: f32,
    /// P6 rising-edge amplitude floor (0: relative threshold only).
    pub p6_min_amplitude: f32,
    /// Supplementary P6-first recovery.
    pub p6_first: bool,
    /// Complex DC subtracted from each chunk.
    pub remove_dc: bool,
    /// Addresses known to be around: they annotate the events (`known`).
    pub known: Option<HashSet<u32>>,
    /// Addressed hypotheses restricted to `known` (all-calls remain).
    pub known_only: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            decode_rate: None,
            frequency_offset_hz: None,
            lowpass_hz: 3_500_000.,
            min_confidence: 0.90,
            p6_min_amplitude: P6_MIN_AMPLITUDE,
            p6_first: true,
            remove_dc: true,
            known: None,
            known_only: false,
        }
    }
}

/// From the device's samples to recovered interrogations.
pub struct Stream {
    channel: ChannelFilter,
    resampler: Option<RationalResampler>,
    receiver: Receiver,
    timing: UplinkTiming,
    sample_rate: u32,
    known: bool,
    /// Decoder samples produced so far.
    decoded: usize,
}

impl Stream {
    pub fn new(sample_rate: u32, center_hz: u32, options: Options) -> Result<Self, String> {
        if sample_rate < MIN_UPLINK_SAMPLE_RATE_HZ {
            return Err(
                "the I/Q rate must be at least 8 MS/s; upsampling cannot restore missing bandwidth"
                    .into(),
            );
        }
        let decode_rate = options
            .decode_rate
            .unwrap_or(if sample_rate.is_multiple_of(4_000_000) {
                sample_rate
            } else {
                MIN_UPLINK_SAMPLE_RATE_HZ
            });
        let timing = UplinkTiming::from_sample_rate(decode_rate).map_err(|e| e.to_string())?;
        if options.lowpass_hz >= decode_rate as f64 / 2. {
            return Err("channel cutoff must fit below decoder-rate Nyquist".into());
        }
        let resampler = (decode_rate != sample_rate)
            .then(|| RationalResampler::new(sample_rate, decode_rate))
            .transpose()?;
        let offset = options
            .frequency_offset_hz
            .unwrap_or(UPLINK_HZ as f64 - center_hz as f64);
        let channel =
            ChannelFilter::new(sample_rate, offset, options.lowpass_hz, options.remove_dc)?;
        let known = options.known.is_some();
        let receiver = Receiver::new(
            timing,
            options.known,
            options.min_confidence,
            options.p6_min_amplitude,
            options.p6_first,
        )
        .with_known_only(options.known_only);
        Ok(Self {
            channel,
            resampler,
            receiver,
            timing,
            sample_rate,
            known,
            decoded: 0,
        })
    }

    pub fn timing(&self) -> UplinkTiming {
        self.timing
    }

    pub fn decode_rate(&self) -> u32 {
        self.timing.sample_rate_hz
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Margin of input samples a caller keeps to place events in time
    /// (frame lookahead, timing searches, the resampler's lookahead).
    pub fn input_lookahead(&self) -> usize {
        let t = self.timing;
        ((t.min_samples_long() + 32 * t.samples_per_bit) as u128 * self.sample_rate as u128)
            .div_ceil(self.decode_rate() as u128) as usize
            + 2 * self
                .resampler
                .as_ref()
                .map_or(0, RationalResampler::input_lookahead)
    }

    /// Decoder samples produced so far (`Recovered.detection.p6_sample`
    /// counts in these).
    pub fn decoded_samples(&self) -> usize {
        self.decoded
    }

    /// Signals which looked like interrogations but made no valid frame.
    pub fn rejected(&self) -> usize {
        self.receiver.rejected()
    }

    /// Noise level in dB, on the scale of `rssi`.
    pub fn noise(&self) -> Option<f64> {
        let noise = self.receiver.noise().filter(|n| *n > 0.)?;
        Some(20. * f64::from(noise).log10())
    }

    /// Filters `chunk` in place, then the interrogations it completes.
    pub fn push(&mut self, chunk: &mut [Complex32]) -> Vec<Recovered> {
        self.channel.apply(chunk);
        match &mut self.resampler {
            Some(resampler) => {
                let converted = resampler.push(chunk, false);
                self.decoded += converted.len();
                self.receiver.push(&converted, false)
            }
            None => {
                self.decoded += chunk.len();
                self.receiver.push(chunk, false)
            }
        }
    }

    /// At the end of the input: the interrogations held for lookahead.
    pub fn finish(&mut self) -> Vec<Recovered> {
        let mut recovered = vec![];
        if let Some(resampler) = &mut self.resampler {
            let tail = resampler.push(&[], true);
            self.decoded += tail.len();
            recovered = self.receiver.push(&tail, false);
        }
        recovered.extend(self.receiver.push(&[], true));
        recovered
    }

    /// The event as the CLI writes it, received at `timestamp`.
    pub fn event(
        &self,
        recovered: &Recovered,
        timestamp: f64,
    ) -> Result<Map<String, Value>, String> {
        event(recovered, timestamp, self.known)
    }
}

/// The flat JSON event of an interrogation received at `timestamp`; `known`:
/// whether addresses were checked against known ones.
pub fn event(
    recovered: &Recovered,
    timestamp: f64,
    known: bool,
) -> Result<Map<String, Value>, String> {
    let round = |x: f64, digits: i32| {
        let scale = 10f64.powi(digits);
        (x * scale).round() / scale
    };
    let mut value = Map::new();
    value.insert("timestamp".into(), timestamp.into());
    match serde_json::to_value(&recovered.message).map_err(|e| e.to_string())? {
        Value::Object(message) => value.extend(message),
        _ => return Err("an uplink message is not a JSON object".into()),
    }
    if known && recovered.address_validation != "all_call_address" {
        value.insert(
            "known".into(),
            (recovered.address_validation == "known_address_match").into(),
        );
    }
    let power = recovered.detection.signal_power as f64;
    if power > 0. {
        value.insert("rssi".into(), round(10. * power.log10(), 2).into());
    }
    value.insert(
        "confidence".into(),
        round(recovered.decision_confidence as f64, 3).into(),
    );
    normalize_output(&mut value);
    Ok(value)
}

/// Move reception measurements to one observation. For ACAS broadcasts only,
/// identify the transmitting aircraft by MID rather than the broadcast AP.
/// Resolution messages keep their addressed target and separate MID sender.
pub fn normalize_output(message: &mut Map<String, Value>) {
    let mut observation = Map::new();
    for key in ["rssi", "confidence"] {
        if let Some(value) = message.remove(key) {
            observation.insert(key.into(), value);
        }
    }
    if !observation.is_empty() {
        message
            .entry("metadata")
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .expect("output metadata is an array")
            .push(observation.into());
    }
    if message.get("uf").and_then(Value::as_str) != Some("16")
        || message.get("kind").and_then(Value::as_str) != Some("acas_b")
        || !message.contains_key("mid")
    {
        return;
    }
    let mid = message.remove("mid").unwrap();
    if let Some(ap) = message.remove("icao24") {
        // Preserve the actual AP field, including its broadcast value. It is
        // no longer presented as the identity of an aircraft.
        message.insert("ap".into(), ap);
    }
    // `known` was evaluated against AP, not against this sender's MID.
    message.remove("known");
    if let Some(sender) = mid.as_str().filter(|address| {
        address.len() == 6
            && address.bytes().all(|c| c.is_ascii_hexdigit())
            && !address.eq_ignore_ascii_case("ffffff")
            && *address != "000000"
    }) {
        message.insert("icao24".into(), sender.to_ascii_lowercase().into());
        message.insert("address_role".into(), "sender".into());
    }
}
