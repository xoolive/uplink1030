//! Receive and decode Mode S interrogations on 1030 MHz, in a terminal or as JSON.

use clap::Parser;
use num_complex::Complex32;
use rs1030::{
    quality::Quality,
    stream::{Options, Stream},
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
mod activity;
mod catalogue;
mod downlink;
mod output;
mod reception;
mod redis;
mod replay;
mod schema;
mod source;
mod timestamps;
mod tui;
use reception::{Link, State};
use source::{Source, SourceError};
use timestamps::{system_now, ArrivalClock, EventContext};

#[derive(Parser, Debug)]
#[command(
    name = "uplink1030",
    version,
    about = "Native streaming Mode S 1030 MHz receiver (JSONL / interactive)"
)]
struct Args {
    /// IQ file/directory, '-' stdin, tcp://host:port or a Desperado SDR URI.
    #[arg(required_unless_present = "replay", conflicts_with = "replay")]
    source: Option<String>,
    /// Replay flat decoded JSONL instead of IQ (one recording per session).
    #[arg(long, value_name = "PATH", conflicts_with_all = ["source", "sample_rate", "decode_rate", "center_freq", "frequency_offset_hz", "format", "known_aircraft", "known_only", "seconds", "start_time", "notch_offset_hz", "debug", "no_p6_first", "no_dc_removal", "lowpass_hz", "min_confidence", "p6_min_amplitude"])]
    replay: Option<String>,
    /// Replay speed; 0 = unpaced, otherwise 0.125..1024 capture seconds per wall second.
    #[arg(long, default_value = "1", requires = "replay")]
    speed: f64,
    /// Trailing capture-time window for displayed rates and distinct targets.
    #[arg(long, default_value = "60")]
    activity_window: f64,
    /// Hide aircraft after this many capture seconds without events.
    #[arg(long, default_value = "60")]
    aircraft_expiry: f64,
    /// Hide radar-code populations after this many capture seconds without events.
    #[arg(long, default_value = "120")]
    radar_expiry: f64,
    /// Structured radar evidence catalogue; names/locations remain tentative.
    #[arg(long, value_name = "PATH")]
    catalogue: Option<String>,
    /// JSON stdout (the default); like jet1090/ship162 -v.
    #[arg(short, long, conflicts_with = "interactive")]
    verbose: bool,
    /// Interactive terminal table; q/Esc/Ctrl-C exits.
    #[arg(short,long,conflicts_with_all=["stats","pretty"])]
    interactive: bool,
    /// Append JSONL events to this file (created if missing), including with the TUI.
    #[arg(short, long, value_name = "PATH")]
    output: Option<String>,
    /// Publish each compact JSON event via Redis pub/sub, awaiting server acceptance.
    #[arg(long, value_name = "URL")]
    redis_url: Option<String>,
    /// Redis pub/sub topic (not a stream or list).
    #[arg(long, default_value = "uplink1030", requires = "redis_url")]
    redis_topic: String,
    /// Seconds between Redis reconnect attempts; 0 warns and skips failed publications.
    #[arg(long, default_value = "5", requires = "redis_url")]
    redis_retry_interval: u64,
    /// Aggregate JSON statistics only.
    #[arg(long)]
    stats: bool,
    /// Pretty JSON on stdout; file output stays JSONL.
    #[arg(long)]
    pretty: bool,
    /// Actual IQ sample rate. GQRX filenames and source URI rate are recognized.
    #[arg(long, alias = "rate")]
    sample_rate: Option<String>,
    /// Decoder sample rate after native resampling. Default: input rate when
    /// divisible by 4M, otherwise 8M (e.g. Airspy 10M -> 8M).
    #[arg(long)]
    decode_rate: Option<String>,
    /// Recording/device center frequency; live hardware is actually tuned here.
    #[arg(long, alias = "freq", alias = "center-frequency")]
    center_freq: Option<String>,
    /// Desired 1030 MHz RF minus recording center (Hz); overrides inferred shift.
    #[arg(long, allow_hyphen_values = true)]
    frequency_offset_hz: Option<f64>,
    /// Raw IQ format: cf32 (default), cu8, cs8, cs16.
    #[arg(long)]
    format: Option<String>,
    /// Independently observed ICAO24 list; annotate matches, retain unknown candidates.
    #[arg(long, value_name = "PATH")]
    known_aircraft: Option<String>,
    /// Exclude unknown addressed hypotheses (all-calls remain visible).
    #[arg(long, requires = "known_aircraft")]
    known_only: bool,
    /// Butterworth channel low-pass cutoff in Hz.
    #[arg(long, default_value = "3500000")]
    lowpass_hz: f64,
    /// Minimum mean DBPSK decision confidence (0..1).
    #[arg(long, default_value = "0.90")]
    min_confidence: f32,
    /// P6 rising-edge amplitude floor for normalized IQ (0 = relative threshold only).
    /// Default: 0 for an Airspy, otherwise 0.025.
    #[arg(long)]
    p6_min_amplitude: Option<f32>,
    /// Use only the original P1/P2 detector, disabling supplementary P6 recovery.
    #[arg(long)]
    no_p6_first: bool,
    /// Disable per-input-chunk complex DC subtraction.
    #[arg(long)]
    no_dc_removal: bool,
    /// Stop after this many seconds of IQ, useful for capture diagnostics.
    #[arg(long)]
    seconds: Option<f64>,
    /// Explicit RFC3339 UTC start for a file with no timestamp in its name.
    #[arg(long)]
    start_time: Option<String>,
    /// Notch an interferer at this offset from the original recording center.
    #[arg(long, allow_hyphen_values = true)]
    notch_offset_hz: Option<f32>,
    /// Recorded jet1090 JSONL (.jsonl or .jsonl.zst) read in step with the
    /// uplink capture clock: annotates events with what 1090 heard before them.
    /// With a live source and --redis-url, jet1090 is followed on Redis instead.
    #[arg(long, value_name = "PATH")]
    downlink: Option<String>,
    /// jet1090's topic on the --redis-url server, followed with live sources
    /// to annotate events with what 1090 heard before them (never filters).
    #[arg(long, default_value = "jet1090", requires = "redis_url")]
    downlink_topic: String,
    /// An address counts as heard on 1090 for this many seconds.
    #[arg(long, default_value = "120")]
    downlink_ttl: f64,
    /// Add demodulator diagnostics to each JSON message (sample position,
    /// detection method, symbol/sync quality, noise, emission time).
    #[arg(long)]
    debug: bool,
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn collect_files(path: &std::path::Path, out: &mut Vec<String>) -> Result<(), SourceError> {
    for entry in std::fs::read_dir(path)? {
        let p = entry?.path();
        if p.is_dir() {
            collect_files(&p, out)?;
        } else if p.file_name().is_some_and(|n| {
            let n = n.to_string_lossy().to_ascii_lowercase();
            [".cf32", ".raw", ".cf32.zst", ".raw.zst"]
                .iter()
                .any(|s| n.ends_with(s))
        }) {
            out.push(p.to_string_lossy().into_owned());
        }
    }
    Ok(())
}
fn load_known(path: &str) -> Result<HashSet<u32>, SourceError> {
    let mut addresses = HashSet::new();
    for line in std::fs::read_to_string(shellexpand::tilde(path).as_ref())?.lines() {
        let token = line.split(',').next().unwrap_or("").trim();
        if token.len() == 6 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
            addresses.insert(u32::from_str_radix(token, 16)?);
        }
    }
    if addresses.is_empty() {
        return Err("ICAO whitelist contains no six-digit hexadecimal addresses".into());
    }
    Ok(addresses)
}

fn same_file(a: &str, b: &str) -> bool {
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        if a == b {
            return true;
        }
        #[cfg(unix)]
        if let (Ok(a), Ok(b)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            use std::os::unix::fs::MetadataExt;
            return a.dev() == b.dev() && a.ino() == b.ino();
        }
        // Opens the files, which would block on a Unix pipe.
        #[cfg(windows)]
        return same_file::is_same_file(a, b).unwrap_or(false);
    }
    false
}

/// `live`: the source runs in real time, so the jet1090 feed on the same
/// Redis server describes the same moments; recordings use --downlink instead.
async fn open_output(
    args: &Args,
    stopped: Arc<AtomicBool>,
    live: bool,
) -> Result<output::Output, SourceError> {
    let publisher = if let Some(url) = &args.redis_url {
        Some(tokio::select! {
            biased;
            _ = redis::cancelled(&stopped) => return Err("Redis connection interrupted".into()),
            publisher = redis::Publisher::connect(url, args.redis_topic.clone(), Duration::from_secs(args.redis_retry_interval)) => publisher?,
        })
    } else {
        None
    };
    let mut output = output::Output::new(
        args.interactive,
        args.output.as_deref(),
        args.pretty,
        args.stats,
    )?;
    output.attach_redis(publisher, stopped.clone());
    if !args.downlink_ttl.is_finite() || args.downlink_ttl <= 0. {
        return Err("--downlink-ttl must be positive".into());
    }
    if let Some(path) = &args.downlink {
        let path = shellexpand::tilde(path).into_owned();
        if args
            .output
            .as_ref()
            .is_some_and(|out| same_file(&path, out))
        {
            return Err("output path would overwrite the downlink recording".into());
        }
        output.attach_downlink(downlink::Downlink::from_file(&path, args.downlink_ttl)?);
    } else if let Some(url) = args.redis_url.as_ref().filter(|_| live) {
        output.attach_downlink(downlink::Downlink::from_redis(
            url,
            args.downlink_topic.clone(),
            args.downlink_ttl,
            stopped,
        )?);
    }
    Ok(output)
}

async fn run() -> Result<(), SourceError> {
    let args = Args::parse();
    let settings = activity::Settings {
        window: args.activity_window,
        aircraft_ttl: args.aircraft_expiry,
        radar_ttl: args.radar_expiry,
    };
    settings.validate()?;
    let sites = args
        .catalogue
        .as_deref()
        .map(catalogue::load)
        .transpose()?
        .unwrap_or_default();
    if let (Some(catalogue), Some(output)) = (&args.catalogue, &args.output) {
        if same_file(shellexpand::tilde(catalogue).as_ref(), output) {
            return Err("output path would overwrite the radar catalogue".into());
        }
    }
    if !args.speed.is_finite() || (args.speed != 0. && !(0.125..=1024.).contains(&args.speed)) {
        return Err("--speed must be 0 (unpaced) or between 0.125 and 1024".into());
    }
    let stopped = Arc::new(AtomicBool::new(false));
    let signal = stopped.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            signal.store(true, Ordering::Relaxed);
        }
    });
    if let Some(path) = &args.replay {
        let path = shellexpand::tilde(path).into_owned();
        if args
            .output
            .as_ref()
            .is_some_and(|out| same_file(&path, out))
        {
            return Err("output path would overwrite the JSONL replay source".into());
        }
        // Validate input readability and its first event before creating/truncating output.
        replay::Reader::open(&path)?.next()?;
        let mut output = open_output(&args, stopped.clone(), false).await?;
        output.configure(settings, sites, true, args.speed);
        replay::run(&path, &mut output, &stopped)?;
        let summary = serde_json::json!({"replay":path,"decoded_messages":output.decoded,"uf_counts":output.counts,"active_radar_codes":output.model.radars.len(),"active_aircraft_candidates":output.model.aircraft.len(),"unattributed_messages":output.model.unattributed,"addressed_messages_are_candidates":true});
        output.finish()?;
        drop(output);
        if args.stats {
            println!("{}", serde_json::to_string_pretty(&summary)?);
        }
        return Ok(());
    }
    if !args.min_confidence.is_finite()
        || !(0.0..=1.0).contains(&args.min_confidence)
        || args
            .p6_min_amplitude
            .is_some_and(|floor| !floor.is_finite() || floor < 0.)
    {
        return Err("invalid confidence or P6 amplitude threshold".into());
    }
    if args.seconds.is_some_and(|s| !s.is_finite() || s <= 0.) {
        return Err("--seconds must be positive and finite".into());
    }
    let known = args.known_aircraft.as_deref().map(load_known).transpose()?;
    let rate = args
        .sample_rate
        .as_deref()
        .map(desperado::parse_si_value::<u32>)
        .transpose()?;
    let requested_decode_rate = args
        .decode_rate
        .as_deref()
        .map(desperado::parse_si_value::<u32>)
        .transpose()?;
    let freq = args
        .center_freq
        .as_deref()
        .map(desperado::parse_si_value::<u32>)
        .transpose()?;
    let format = args
        .format
        .as_deref()
        .map(str::parse::<desperado::IqFormat>)
        .transpose()?;
    let explicit_start = args
        .start_time
        .as_deref()
        .map(chrono::DateTime::parse_from_rfc3339)
        .transpose()?
        .map(|t| t.timestamp() as f64 + t.timestamp_subsec_nanos() as f64 / 1e9);
    let mut specs = vec![];
    let source_arg = args.source.as_deref().ok_or("missing IQ source")?;
    if std::path::Path::new(source_arg).is_dir() {
        collect_files(std::path::Path::new(source_arg), &mut specs)?;
        specs.sort();
    } else {
        specs.push(source_arg.to_owned());
    }
    if specs.is_empty() {
        return Err("no raw IQ files found".into());
    }
    if let Some(path) = &args.output {
        if let Some(known) = &args.known_aircraft {
            if same_file(shellexpand::tilde(known).as_ref(), path) {
                return Err("output path would overwrite the aircraft whitelist".into());
            }
        }
        for spec in &specs {
            let s: Source = spec.parse()?;
            // Reject an obvious accidental overwrite; canonicalize existing paths
            // before opening the output file. Includes symlink aliases.
            if let Some(input) = s.file_path() {
                if same_file(input, path) {
                    return Err("output path would overwrite the IQ source".into());
                }
            }
        }
    }
    let live = specs
        .iter()
        .any(|spec| spec.parse::<Source>().is_ok_and(|s| s.is_live()));
    let mut output = open_output(&args, stopped.clone(), live).await?;
    output.configure(settings, sites, false, 1.);
    let mut total_samples = 0usize;
    let mut total_decoder_samples = 0usize;
    let mut resampled_sources = 0usize;
    let mut rejected = 0usize;
    let mut source_count = 0;
    let mut quit = false;
    let mut remaining = specs.iter();
    while let Some(spec) = remaining.next() {
        // Separate recordings can use unrelated UTC/relative clocks. Keep JSON totals,
        // but never mix their rolling activity or scan histories.
        if source_count > 0 {
            output.reset_view();
        }
        let mut source: Source = spec.parse()?;
        source.configure(rate, freq, format);
        if source.sample_rate < rs1030::dsp::timing::MIN_UPLINK_SAMPLE_RATE_HZ {
            return Err("actual IQ rate must be at least 8 MS/s; upsampling cannot restore missing bandwidth".into());
        }
        let offset = args
            .frequency_offset_hz
            .unwrap_or(rs1030::stream::UPLINK_HZ as f64 - source.center_frequency as f64);
        let options = Options {
            decode_rate: requested_decode_rate,
            frequency_offset_hz: Some(offset),
            lowpass_hz: args.lowpass_hz,
            min_confidence: args.min_confidence,
            p6_min_amplitude: args
                .p6_min_amplitude
                .unwrap_or_else(|| source.p6_min_amplitude()),
            p6_first: !args.no_p6_first,
            remove_dc: !args.no_dc_removal,
            known: known.clone(),
            known_only: args.known_only,
        };
        let mut stream = Stream::new(source.sample_rate, source.center_frequency, options.clone())?;
        let decode_rate = stream.decode_rate();
        if decode_rate != source.sample_rate {
            resampled_sources += 1;
        }
        let mut notch = args
            .notch_offset_hz
            .map(|f| NotchFilter::new(f, source.sample_rate))
            .transpose()?;
        let start = explicit_start
            .or(source.start_timestamp)
            .or_else(|| source.is_live().then(system_now));
        let sample_rate = source.sample_rate;
        // Retain anchors through frame lookahead, timing searches and centered
        // FIR lookahead. Pruning happens after event emission, never before it.
        let retain_input = stream.input_lookahead();
        let new_context = || EventContext {
            decode_rate,
            start,
            debug: args.debug,
            known: known.is_some(),
            arrivals: source
                .is_live()
                .then(|| ArrivalClock::new(sample_rate, retain_input)),
        };
        let max_samples = args
            .seconds
            .map(|seconds| (seconds * sample_rate as f64) as usize);
        source_count += 1;
        if !args.interactive {
            eprintln!(
                "{spec}: {sample_rate} input samples/s, {decode_rate} decoder samples/s, center {} Hz, signal offset {offset} Hz, {}",
                source.center_frequency,
                if args.known_only {
                    "known-only ICAO filtering enabled"
                } else if known.is_some() {
                    "known ICAO annotation enabled; unknown candidates retained"
                } else {
                    "blind candidate addresses (no independent AP checksum)"
                }
            );
        }
        let live = source.is_live();
        output.file = source.file_path().is_some();
        let device = source.is_device();
        output.link = device.then(Link::new);
        // Samples of the previous connections, and what the screen shows: files
        // progress with their samples, devices with time, lost or not.
        let mut received = 0usize;
        let opened = Instant::now();
        let elapsed = |samples: usize| {
            if device {
                opened.elapsed().as_secs_f64()
            } else {
                samples as f64 / sample_rate as f64
            }
        };
        // Once, or until told to stop: a device which fails is opened again, with a
        // new receiver since the samples are not contiguous.
        loop {
            let mut samples = 0usize;
            let mut context = new_context();
            output.receiver(Quality::new(sample_rate, device));
            if !output.poll(spec, elapsed(received), false)? {
                quit = true;
                break;
            }
            // Failures of the outputs stop the program, whatever the source.
            let mut fatal = false;
            let result = source::for_each_sample_chunk(&source, |chunk| {
                let result = (|mut chunk: Vec<Complex32>| {
                    let arrival_time = system_now();
                    let arrival = Instant::now();
                    let read_len = chunk.len();
                    if stopped.load(Ordering::Relaxed)
                        || !output.poll(spec, elapsed(samples), false)?
                    {
                        quit = true;
                        return Ok(false);
                    }
                    if let Some(quality) = &mut output.quality {
                        quality.record(&chunk, arrival);
                    }
                    if read_len > 0 {
                        if let Some(link) = &mut output.link {
                            if link.state == State::Reconnecting && !args.interactive {
                                eprintln!("{spec}: receiving again");
                            }
                            link.received();
                        }
                    }
                    if let Some(max) = max_samples {
                        chunk.truncate(max.saturating_sub(received + samples));
                    }
                    if let Some(clock) = &mut context.arrivals {
                        clock.record(samples, read_len, chunk.len(), arrival_time);
                    }
                    if let Some(notch) = &mut notch {
                        notch.apply(&mut chunk);
                    }
                    samples += chunk.len();
                    let before = stream.decoded_samples();
                    for r in stream.push(&mut chunk) {
                        if stopped.load(Ordering::Relaxed) {
                            break;
                        }
                        emit(&mut output, r, &context)?;
                    }
                    total_decoder_samples += stream.decoded_samples() - before;
                    output.reception(stream.rejected(), stream.noise());
                    quit |= stopped.load(Ordering::Relaxed);
                    if let Some(clock) = &mut context.arrivals {
                        clock.prune(samples);
                    }
                    output.advance(if live {
                        arrival_time
                    } else {
                        start.unwrap_or(0.) + samples as f64 / sample_rate as f64
                    });
                    if let Some(quality) = &mut output.quality {
                        quality.busy(arrival.elapsed());
                    }
                    Ok(!quit && max_samples.is_none_or(|max| received + samples < max))
                })(chunk);
                fatal |= result.is_err();
                result
            })
            .await;
            let failure = match result {
                Err(error) if fatal || !device => return Err(error),
                Err(error) => Some(error.to_string()),
                Ok(()) => None,
            };
            if !quit {
                let before = stream.decoded_samples();
                for r in stream.finish() {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    emit(&mut output, r, &context)?;
                }
                total_decoder_samples += stream.decoded_samples() - before;
            }
            quit |= stopped.load(Ordering::Relaxed);
            rejected += stream.rejected();
            total_samples += samples;
            received += samples;
            let (Some(failure), false) = (failure, quit) else {
                break;
            };
            output.flush()?;
            let delay = output
                .link
                .get_or_insert_with(Link::new)
                .failed(failure.clone());
            if !args.interactive {
                eprintln!("{spec}: {failure}; retrying in {} s", delay.as_secs());
            }
            let retry_at = Instant::now() + delay;
            while !quit && Instant::now() < retry_at {
                tokio::time::sleep(Duration::from_millis(50)).await;
                output.advance(system_now());
                quit = stopped.load(Ordering::Relaxed)
                    || !output.poll(spec, elapsed(received), false)?;
            }
            if quit {
                break;
            }
            stream = Stream::new(source.sample_rate, source.center_frequency, options.clone())?;
        }
        let elapsed = elapsed(received);
        output.flush()?;
        if quit {
            break;
        }
        if output.is_interactive() && remaining.len() == 0 {
            while !stopped.load(Ordering::Relaxed)
                && !output.restart
                && output.poll(spec, elapsed, true)?
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            if output.restart {
                output.reset_activity();
                remaining = specs.iter();
                source_count = 0;
                total_samples = 0;
                total_decoder_samples = 0;
                resampled_sources = 0;
                rejected = 0;
            }
        }
    }
    let mut summary = serde_json::json!({"sources_processed":source_count,"samples_processed":total_samples,"decoded_messages":output.decoded,"undecoded_signals":rejected,"uf_counts":output.counts,"addressed_messages_are_candidates":true});
    if resampled_sources > 0 {
        summary["decoder_samples_processed"] = total_decoder_samples.into();
        summary["resampled_sources"] = resampled_sources.into();
    }
    let failure = output.link.take().and_then(|link| link.failure);
    output.finish()?;
    drop(output);
    // The terminal interface took its messages away with it.
    if let (Some(last), true) = (failure, args.interactive) {
        eprintln!(
            "last source error, {}: {}{}",
            last.time,
            last.message,
            if last.count > 1 {
                format!(" (×{})", last.count)
            } else {
                String::new()
            }
        );
    }
    if args.stats {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    }
    Ok(())
}

fn emit(
    out: &mut output::Output,
    r: rs1030::dsp::receiver::Recovered,
    context: &EventContext,
) -> Result<(), SourceError> {
    use serde_json::Value;
    let p6 = r.detection.p6_sample;
    let seconds = p6 as f64 / context.decode_rate as f64;
    // jet1090 convention: `timestamp` is the reception time. Live sources use
    // host chunk arrival (the sample clock drifts with dropped samples); files
    // use their UTC start plus sample position, else seconds since file start.
    let timestamp = context
        .reception_time(p6)
        .or(context.start.map(|start| start + seconds))
        .unwrap_or(seconds);
    let mut value = rs1030::stream::event(&r, timestamp, context.known)?;
    if context.debug {
        let debug = serde_json::json!({
            "seconds": seconds,
            "p6_sample": p6,
            "detection_method": r.detection_method,
            "demodulation_offset_samples": r.demodulation_offset_samples,
            "phase_rotation_rad": r.phase_rotation_rad,
            "symbol_coherence": r.symbol_coherence,
            "sync_correlation": r.sync_correlation,
            "signal_power": r.detection.signal_power,
            "noise_mag": r.detection.noise_mag,
            "threshold_mag": r.detection.threshold_mag,
            "decoded_at": system_now(),
        });
        if let Value::Object(debug) = debug {
            value.extend(debug);
        }
    }
    out.message(Value::Object(value))
}

struct NotchFilter {
    coefficient: f32,
    gain: f32,
    previous_1: Complex32,
    previous_2: Complex32,
}
impl NotchFilter {
    fn new(offset: f32, rate: u32) -> Result<Self, SourceError> {
        let c = -2. * (std::f32::consts::TAU * offset / rate as f32).cos();
        if !offset.is_finite() || (2. + c).abs() < 1e-4 {
            return Err("notch frequency too close to DC; use the DC remover instead".into());
        }
        Ok(Self {
            coefficient: c,
            gain: 1. / (2. + c),
            previous_1: Complex32::default(),
            previous_2: Complex32::default(),
        })
    }
    fn apply(&mut self, iq: &mut [Complex32]) {
        for s in iq {
            let x = *s;
            *s = (x + self.coefficient * self.previous_1 + self.previous_2) * self.gain;
            self.previous_2 = self.previous_1;
            self.previous_1 = x;
        }
    }
}
