//! JSONL recording is independent of TUI filters and replay presentation.
use crate::{
    activity::{Message, Model, Settings},
    downlink::Downlink,
    reception::Link,
    redis::Publisher,
    source::SourceError,
    tui::{Action, End, Status, Ui},
};
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use rs1030::quality::Quality;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, IsTerminal, Read, Seek, SeekFrom, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

type Screen = Terminal<CrosstermBackend<io::Stdout>>;

/// Preserve earlier sessions, including a final JSON record without a newline.
struct AppendWriter {
    inner: io::BufWriter<std::fs::File>,
    needs_separator: bool,
}
impl AppendWriter {
    fn open(path: &str) -> io::Result<Self> {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)?;
        let mut last = *b"\n";
        if file.metadata()?.len() > 0 {
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
        }
        Ok(Self {
            inner: io::BufWriter::new(file),
            needs_separator: last[0] != b'\n',
        })
    }
}
impl Write for AppendWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !bytes.is_empty() && self.needs_separator {
            self.inner.write_all(b"\n")?;
            self.needs_separator = false;
        }
        self.inner.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Short names of the catalogue candidates: "Name: remark | evidence…" keeps the name.
fn candidate_names(candidates: &[String]) -> Vec<String> {
    let mut names: Vec<_> = candidates
        .iter()
        .filter_map(|candidate| candidate.split(" | ").next())
        .map(|name| name.split(": ").next().unwrap_or(name).to_owned())
        .collect();
    names.sort();
    names.dedup();
    names
}
pub struct Output {
    writer: Option<Box<dyn Write>>,
    redis: Option<Publisher>,
    redis_waiting: bool,
    downlink: Option<Downlink>,
    stopped: Arc<AtomicBool>,
    stdout_json: bool,
    pretty: bool,
    screen: Option<Screen>,
    last_draw: Instant,
    pub model: Model,
    ui: Ui,
    track_activity: bool,
    sites: BTreeMap<String, Vec<String>>,
    pub replay: bool,
    /// The source is a file: it has an end, and can be read again.
    pub file: bool,
    pub paused: bool,
    pub speed: f64,
    pub restart: bool,
    pub counts: BTreeMap<u8, usize>,
    pub decoded: usize,
    rejected: usize,
    noise: Option<f64>,
    /// The connection to a device; None for other sources.
    pub link: Option<Link>,
    pub quality: Option<Quality>,
}
impl Output {
    pub fn new(
        interactive: bool,
        path: Option<&str>,
        pretty: bool,
        stats: bool,
    ) -> Result<Self, SourceError> {
        if interactive && (!io::stdout().is_terminal() || !io::stdin().is_terminal()) {
            return Err(
                "interactive output requires a terminal; use JSON output when piping".into(),
            );
        }
        let writer = path
            .map(|p| AppendWriter::open(p).map(|writer| Box::new(writer) as Box<dyn Write>))
            .transpose()?;
        let mut result = Self {
            writer,
            redis: None,
            redis_waiting: false,
            downlink: None,
            stopped: Arc::new(AtomicBool::new(false)),
            stdout_json: !interactive && !stats,
            pretty,
            screen: None,
            last_draw: Instant::now() - Duration::from_secs(1),
            model: Model::new(Settings::default()),
            ui: Ui::default(),
            track_activity: interactive,
            sites: BTreeMap::new(),
            replay: false,
            file: false,
            paused: false,
            speed: 1.,
            restart: false,
            counts: BTreeMap::new(),
            decoded: 0,
            rejected: 0,
            noise: None,
            link: None,
            quality: None,
        };
        if interactive {
            terminal::enable_raw_mode()?;
            if let Err(e) = execute!(io::stdout(), EnterAlternateScreen, EnableMouseCapture) {
                let _ = terminal::disable_raw_mode();
                return Err(e.into());
            }
            match Terminal::new(CrosstermBackend::new(io::stdout())) {
                Ok(screen) => result.screen = Some(screen),
                Err(e) => {
                    let _ = execute!(io::stdout(), DisableMouseCapture, LeaveAlternateScreen);
                    let _ = terminal::disable_raw_mode();
                    return Err(e.into());
                }
            }
        }
        Ok(result)
    }
    pub fn attach_downlink(&mut self, downlink: Downlink) {
        self.downlink = Some(downlink);
    }
    pub fn attach_redis(&mut self, publisher: Option<Publisher>, stopped: Arc<AtomicBool>) {
        self.redis = publisher;
        self.stopped = stopped;
    }
    /// Bridge the synchronous DSP/file callbacks to acknowledged asynchronous I/O.
    /// The CLI uses Tokio's multithread runtime; block_in_place keeps its signal
    /// and networking drivers alive. Keyboard polling remains responsive on stalls.
    fn publish(&mut self, line: &str) -> Result<(), SourceError> {
        let Some(mut publisher) = self.redis.take() else {
            return Ok(());
        };
        let stopped = self.stopped.clone();
        self.redis_waiting = true;
        let result = tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                let publication = publisher.publish(line, &stopped);
                tokio::pin!(publication);
                loop {
                    tokio::select! {
                        biased;
                        _ = &mut publication => return Ok(()),
                        _ = tokio::time::sleep(Duration::from_millis(50)) => {
                            match self.poll("Redis acknowledgement pending", self.model.now-self.model.start.unwrap_or(self.model.now), false) {
                                Ok(false) => stopped.store(true, Ordering::Relaxed),
                                Err(error) => { stopped.store(true, Ordering::Relaxed); return Err(error); },
                                Ok(true) => {},
                            }
                        },
                    }
                }
            })
        });
        self.redis = Some(publisher);
        self.redis_waiting = false;
        result
    }
    /// Explicit final network drain. Never rely on Drop to schedule async work.
    pub fn finish(&mut self) -> Result<(), SourceError> {
        let redis_result: Result<(), SourceError> = if let Some(mut publisher) = self.redis.take() {
            tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(publisher.finish())
            })
            .map_err(Into::into)
        } else {
            Ok(())
        };
        let file_result = self.flush();
        file_result.and(redis_result)
    }
    pub fn configure(
        &mut self,
        settings: Settings,
        sites: BTreeMap<String, Vec<String>>,
        replay: bool,
        speed: f64,
    ) {
        self.model = Model::new(settings);
        self.sites = sites;
        self.replay = replay;
        self.speed = speed;
        self.track_activity |= replay;
    }
    pub fn reset_view(&mut self) {
        self.model = Model::new(self.model.settings.clone());
        self.ui.reset();
        self.rejected = 0;
        self.noise = None;
    }
    pub fn reset_activity(&mut self) {
        self.reset_view();
        self.counts.clear();
        self.decoded = 0;
        self.restart = false;
    }
    pub fn advance(&mut self, time: f64) {
        if self.track_activity {
            self.model.advance(time);
        }
    }
    /// Signals rejected so far by the receiver of the current source, and noise in dB.
    pub fn reception(&mut self, rejected: usize, noise: Option<f64>) {
        if self.track_activity {
            let new = rejected.saturating_sub(self.rejected);
            if new > 0 {
                self.model.reject(new);
            }
        }
        self.rejected = rejected;
        self.noise = noise;
    }
    /// A new receiver counts and measures from the start.
    pub fn receiver(&mut self, quality: Quality) {
        self.rejected = 0;
        self.noise = None;
        self.quality = Some(quality);
    }
    pub fn message(&mut self, mut value: Value) -> Result<(), SourceError> {
        if let (Some(downlink), Value::Object(event)) = (&mut self.downlink, &mut value) {
            downlink.annotate(event);
        }
        if let (Some(quality), Some(rssi)) = (
            &mut self.quality,
            crate::schema::observation(&value, "rssi").as_f64(),
        ) {
            quality.level(rssi);
        }
        let parsed = if self.track_activity {
            Some(
                Message::parse(value.clone())
                    .map_err(|e| format!("invalid activity event: {e}"))?,
            )
        } else {
            None
        };
        let uf = value["uf"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(255);
        *self.counts.entry(uf).or_default() += 1;
        self.decoded += 1;
        if self.writer.is_some() || self.stdout_json || self.redis.is_some() {
            let line = serde_json::to_string(&value)?;
            self.publish(&line)?;
            if let Some(w) = self.writer.as_mut() {
                writeln!(w, "{line}")?;
                w.flush()?;
            }
            if self.stdout_json {
                let mut stdout = io::stdout().lock();
                if self.pretty {
                    writeln!(stdout, "{}", serde_json::to_string_pretty(&value)?)?;
                } else {
                    writeln!(stdout, "{line}")?;
                }
                stdout.flush()?;
            }
        }
        if let Some(m) = parsed {
            self.model.ingest(m);
        }
        Ok(())
    }
    pub fn poll(&mut self, source: &str, seconds: f64, ended: bool) -> Result<bool, SourceError> {
        if self.screen.is_none() {
            return Ok(true);
        }
        // Decoding an IQ file again would record or publish its events twice, and
        // find a --downlink recording already read to its end.
        let restart = self.replay
            || (ended
                && self.file
                && self.writer.is_none()
                && self.redis.is_none()
                && self.downlink.is_none());
        let sites = &self.sites;
        let names = |code: &str| {
            sites
                .get(code)
                .map(|v| candidate_names(v))
                .unwrap_or_default()
        };
        while event::poll(Duration::ZERO)? {
            let key = match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => key,
                Event::Mouse(mouse) => match self.ui.mouse(mouse) {
                    Some(code) => code.into(),
                    None => continue,
                },
                _ => continue,
            };
            match self.ui.key(key, &self.model, &names, self.replay, restart) {
                Action::Quit => return Ok(false),
                Action::Pause => self.paused = !self.paused,
                Action::Faster => self.speed = (self.speed.max(0.125) * 2.).min(1024.),
                Action::Slower => self.speed = (self.speed / 2.).max(0.125),
                Action::Restart => self.restart = true,
                Action::None => (),
            }
        }
        if ended || self.last_draw.elapsed() >= Duration::from_millis(100) {
            self.model.expire();
            let mode = if self.redis_waiting {
                "redis wait"
            } else if ended {
                "ended"
            } else if let Some(link) = &self.link {
                link.name()
            } else if self.replay && self.paused {
                "paused"
            } else if self.replay {
                "replay"
            } else if self.file {
                "decoding"
            } else {
                "receiving"
            };
            let filename = if self.link.is_some() {
                source.split('?').next().unwrap_or(source)
            } else {
                std::path::Path::new(source)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(source)
            };
            let status = Status {
                mode,
                seconds,
                speed: self.replay.then_some(self.speed),
                noise: self.noise,
                downlink: self.downlink.as_ref().map(|d| d.summary(self.model.now)),
                source: filename,
                link: self.link.as_ref(),
                report: self.quality.as_ref().and_then(Quality::report),
                end: ended.then_some(End {
                    file: self.file || self.replay,
                    restart,
                }),
            };
            let hints = |code: &str| {
                sites.get(code).cloned().unwrap_or_else(|| {
                    vec!["no catalogue candidate | a code alone cannot locate a radar".into()]
                })
            };
            self.screen
                .as_mut()
                .unwrap()
                .draw(|frame| self.ui.draw(frame, &self.model, &status, &names, &hints))?;
            self.last_draw = Instant::now();
        }
        Ok(true)
    }
    pub fn flush(&mut self) -> Result<(), SourceError> {
        if let Some(w) = &mut self.writer {
            w.flush()?;
        }
        Ok(())
    }
    pub fn is_interactive(&self) -> bool {
        self.screen.is_some()
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        // Error paths still attempt a bounded drain; successful paths call finish
        // explicitly so delivery failures can propagate to the exit status.
        if !std::thread::panicking() {
            if let Err(error) = self.finish() {
                eprintln!("uplink1030: output shutdown failed: {error}");
            }
        } else {
            let _ = self.flush();
        }
        if self.screen.is_some() {
            let _ = execute!(io::stdout(), DisableMouseCapture, LeaveAlternateScreen);
            let _ = terminal::disable_raw_mode();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_list_all_candidates_without_provenance_or_claim_counts() {
        assert!(candidate_names(&[]).is_empty());
        assert_eq!(
            candidate_names(&[
                "Beta: airport radar | source b".into(),
                "Alpha | source a".into(),
                "Alpha | source c".into()
            ]),
            ["Alpha", "Beta"]
        );
    }
}
