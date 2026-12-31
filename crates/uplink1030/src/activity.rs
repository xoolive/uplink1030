//! Capture-time activity model shared by live reception and JSONL replay.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const MAX_EVENTS: usize = 20_000;
const HISTORY: f64 = 300.;

/// Who talks to whom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Panel {
    /// Ground radars, by interrogator code.
    #[default]
    Radars,
    /// Aircraft interrogated by radars.
    Aircraft,
    /// Aircraft interrogated by, or broadcasting to, other aircraft.
    Tcas,
}
impl Panel {
    /// Intervals needed for a recurrence: a radar mixes many aircraft.
    fn support(self) -> usize {
        match self {
            Self::Radars => 10,
            _ => 3,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub window: f64,
    pub aircraft_ttl: f64,
    pub radar_ttl: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            window: 60.,
            aircraft_ttl: 60.,
            radar_ttl: 120.,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if [self.window, self.aircraft_ttl, self.radar_ttl]
            .iter()
            .any(|x| !x.is_finite() || *x <= 0. || *x > 3600.)
        {
            return Err(
                "activity window and expiry must be finite, positive and at most 3600 seconds"
                    .into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Message {
    pub time: f64,
    pub uf: u8,
    pub address: String,
    pub code: Option<String>,
    pub bds: Option<String>,
    pub known: Option<bool>,
    /// The address is that of the transmitter: TCAS broadcasts only, any other
    /// interrogation names its target.
    pub sent: bool,
    pub value: Value,
}
impl Message {
    pub fn parse(value: Value) -> Result<Self, String> {
        let time = value["timestamp"]
            .as_f64()
            .filter(|t| t.is_finite())
            .ok_or("missing finite timestamp")?;
        let uf = value["uf"]
            .as_str()
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|u| *u <= 31)
            .ok_or("expected flat string uf in 0..31")?;
        let sent = uf == 16 && value["kind"] == "acas_b";
        let address = crate::schema::activity_address(&value)
            .filter(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or("expected six-digit icao24")?
            .to_ascii_lowercase();
        let frame = value["frame"].as_str().ok_or("missing flat frame")?;
        if ![14, 28].contains(&frame.len()) || !frame.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("frame must contain 14 or 28 hexadecimal digits".into());
        }
        let code = value["interrogator"]
            .as_str()
            .filter(|s| valid_code(s))
            .map(str::to_owned);
        let bds = value["bds"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        for key in ["known", "seen_1090"] {
            if !value[key].is_null() && !value[key].is_boolean() {
                return Err(format!("{key} must be boolean when present"));
            }
        }
        // Heard on 1090 is independent evidence, like a known-aircraft list.
        let known = match (value["known"].as_bool(), value["seen_1090"].as_bool()) {
            (None, None) => None,
            (k, s) => Some(k.unwrap_or(false) || s.unwrap_or(false)),
        };
        // Airborne ACAS has no ground interrogator identity, even if an input is enriched incorrectly.
        Ok(Self {
            time,
            uf,
            address,
            code: if uf == 0 { None } else { code },
            bds,
            known,
            sent,
            value,
        })
    }
    pub fn addressed(&self) -> bool {
        self.uf != 11 && self.address != "ffffff"
    }
    pub fn air_to_air(&self) -> bool {
        matches!(self.uf, 0 | 16)
    }
}
pub fn valid_code(s: &str) -> bool {
    let (prefix, max) = if s.starts_with("II") {
        ("II", 15)
    } else if s.starts_with("SI") {
        ("SI", 63)
    } else {
        return false;
    };
    s.strip_prefix(prefix)
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| n <= max && s == format!("{prefix}{n}"))
}

#[derive(Clone)]
pub struct Observation {
    pub time: f64,
    pub uf: u8,
    pub address: Option<String>,
    pub code: Option<String>,
    pub bds: Option<String>,
    pub known: bool,
    pub sent: bool,
}
#[derive(Default)]
pub struct Activity {
    pub last: f64,
    pub total: usize,
    pub latest: Option<Message>,
    pub events: VecDeque<Observation>,
    pub truncated: bool,
    bursts: BTreeMap<String, Burst>,
    gaps: VecDeque<Gap>,
    /// Requests of one register by one code to one aircraft: last and burst onset.
    requests: BTreeMap<(String, String, String), (f64, f64)>,
    request_gaps: VecDeque<RequestGap>,
}
struct RequestGap {
    time: f64,
    interval: f64,
    code: String,
    bds: String,
}
/// How often a register is asked to the same aircraft.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recurrence {
    pub period: f64,
    pub support: usize,
}
struct Burst {
    last: f64,
    onset: f64,
    known: bool,
}
struct Gap {
    time: f64,
    interval: f64,
    target: String,
    known: bool,
}
#[derive(Debug)]
pub struct Scan {
    pub period: f64,
    pub iqr: f64,
    pub support: usize,
    pub targets: usize,
    pub known: bool,
    pub ambiguous: bool,
}
impl Activity {
    fn observe(&mut self, m: &Message, now: f64, radar: bool) {
        self.last = now;
        self.total += 1;
        self.events.push_back(Observation {
            time: now,
            uf: m.uf,
            address: m.addressed().then(|| m.address.clone()),
            code: m.code.clone(),
            bds: m.bds.clone(),
            known: m.known == Some(true),
            sent: m.sent,
        });
        if self.events.len() > MAX_EVENTS {
            self.events.pop_front();
            self.truncated = true;
        }
        if radar && m.addressed() && [4, 5].contains(&m.uf) {
            if let Some(b) = self.bursts.get_mut(&m.address) {
                if now - b.last > 0.5 {
                    let interval = now - b.onset;
                    if interval > 2. && interval < 20. {
                        self.gaps.push_back(Gap {
                            time: now,
                            interval,
                            target: m.address.clone(),
                            known: b.known && m.known == Some(true),
                        });
                    }
                    b.onset = now;
                    b.known = m.known == Some(true);
                }
                b.last = now;
            } else if self.bursts.len() < MAX_EVENTS {
                self.bursts.insert(
                    m.address.clone(),
                    Burst {
                        last: now,
                        onset: now,
                        known: m.known == Some(true),
                    },
                );
            } else {
                self.truncated = true;
            }
            if self.gaps.len() > MAX_EVENTS {
                self.gaps.pop_front();
                self.truncated = true;
            }
        }
        if let (false, Some(code), Some(bds)) = (m.air_to_air(), &m.code, &m.bds) {
            let key = (m.address.clone(), code.clone(), bds.clone());
            if let Some((last, onset)) = self.requests.get_mut(&key) {
                if now - *last > 0.5 {
                    let interval = now - *onset;
                    if interval > 2. && interval < 20. {
                        self.request_gaps.push_back(RequestGap {
                            time: now,
                            interval,
                            code: key.1,
                            bds: key.2,
                        });
                    }
                    *onset = now;
                }
                *last = now;
            } else if self.requests.len() < MAX_EVENTS {
                self.requests.insert(key, (now, now));
            }
            if self.request_gaps.len() > MAX_EVENTS {
                self.request_gaps.pop_front();
            }
        }
        self.latest = Some(m.clone());
    }
    /// Time between two requests of a register to the same aircraft, over the last
    /// five minutes: the median of the most common interval (within 0.15 s), when
    /// it has `support` intervals and half of them all. Missed requests give
    /// multiples of the period, and several radars sharing a code give none.
    pub fn recurrence(
        &self,
        now: f64,
        bds: &str,
        code: Option<&str>,
        support: usize,
    ) -> Option<Recurrence> {
        let mut gaps: Vec<f64> = self
            .request_gaps
            .iter()
            .filter(|g| now - g.time < HISTORY && g.bds == bds)
            .filter(|g| code.is_none_or(|code| g.code == code))
            .map(|g| g.interval)
            .collect();
        gaps.sort_by(f64::total_cmp);
        let mut best = 0..0;
        let mut end = 0;
        for start in 0..gaps.len() {
            while end < gaps.len() && gaps[end] - gaps[start] <= 0.3 {
                end += 1;
            }
            if end - start > best.len() {
                best = start..end;
            }
        }
        (best.len() >= support.max(1) && best.len() * 2 >= gaps.len()).then(|| Recurrence {
            period: gaps[best.start + best.len() / 2],
            support: best.len(),
        })
    }
    /// Whether the address was heard on 1090 MHz.
    pub fn heard(&self) -> bool {
        self.latest
            .as_ref()
            .is_some_and(|m| m.value["seen_1090"].as_bool() == Some(true))
    }
    fn prune(&mut self, now: f64, window: f64) {
        while self.events.front().is_some_and(|e| e.time <= now - window) {
            self.events.pop_front();
        }
        while self.gaps.front().is_some_and(|e| e.time <= now - HISTORY) {
            self.gaps.pop_front();
        }
        self.bursts.retain(|_, b| now - b.last < HISTORY);
        while self
            .request_gaps
            .front()
            .is_some_and(|g| g.time <= now - HISTORY)
        {
            self.request_gaps.pop_front();
        }
        self.requests.retain(|_, r| now - r.0 < HISTORY);
    }
    pub fn scan(&self, now: f64) -> Option<Scan> {
        let all: Vec<_> = self
            .gaps
            .iter()
            .filter(|g| now - g.time < HISTORY)
            .collect();
        let supported: Vec<_> = all.iter().copied().filter(|g| g.known).collect();
        let known = supported.len() >= 20;
        let gaps = if known { supported } else { all };
        if gaps.len() < 20 {
            return None;
        }
        let mut bins = [0usize; 720];
        for g in &gaps {
            bins[((g.interval - 2.) / 0.025).floor() as usize] += 1;
        }
        // Integrated ±0.15 s support avoids bin-boundary instability.
        let score = |i: usize| {
            bins[i.saturating_sub(6)..=(i + 6).min(719)]
                .iter()
                .sum::<usize>()
        };
        let peak = (0..720).max_by_key(|i| (score(*i), std::cmp::Reverse(*i)))?;
        let mode = 2. + (peak as f64 + 0.5) * 0.025;
        let near: Vec<_> = gaps
            .iter()
            .filter(|g| (g.interval - mode).abs() <= 0.15)
            .collect();
        if near.len() < 10 {
            return None;
        }
        let mut values: Vec<_> = near.iter().map(|g| g.interval).collect();
        values.sort_by(f64::total_cmp);
        let targets = near
            .iter()
            .map(|g| &g.target)
            .collect::<BTreeSet<_>>()
            .len();
        let second = (0usize..720)
            .filter(|i| i.abs_diff(peak) > 12)
            .map(score)
            .max()
            .unwrap_or(0);
        Some(Scan {
            period: values[values.len() / 2],
            iqr: values[3 * values.len() / 4] - values[values.len() / 4],
            support: values.len(),
            targets,
            known,
            ambiguous: second * 2 >= near.len() || targets < 2,
        })
    }
}

pub struct Model {
    pub settings: Settings,
    pub now: f64,
    pub start: Option<f64>,
    pub radars: BTreeMap<String, Activity>,
    pub aircraft: BTreeMap<String, Activity>,
    pub tcas: BTreeMap<String, Activity>,
    pub total: usize,
    pub unattributed: usize,
    /// Time, valid messages and rejected signals.
    received: VecDeque<(f64, usize, usize)>,
    last_prune: f64,
}
impl Model {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            now: 0.,
            start: None,
            radars: BTreeMap::new(),
            aircraft: BTreeMap::new(),
            tcas: BTreeMap::new(),
            received: VecDeque::new(),
            total: 0,
            unattributed: 0,
            last_prune: f64::NEG_INFINITY,
        }
    }
    pub fn advance(&mut self, now: f64) {
        if self.start.is_none() {
            self.start = Some(now);
            self.now = now;
        }
        self.now = self.now.max(now);
        if self.now - self.last_prune < 0.25 {
            return;
        }
        self.expire();
    }
    /// Force exact expiry at a presentation/EOF boundary, independently of sweep cadence.
    pub fn expire(&mut self) {
        self.last_prune = self.now;
        self.radars
            .retain(|_, a| self.now - a.last < self.settings.radar_ttl);
        for aircraft in [&mut self.aircraft, &mut self.tcas] {
            aircraft.retain(|_, a| self.now - a.last < self.settings.aircraft_ttl);
        }
        for a in self
            .radars
            .values_mut()
            .chain(self.aircraft.values_mut())
            .chain(self.tcas.values_mut())
        {
            a.prune(self.now, self.settings.window);
        }
        let start = self.now - self.settings.window;
        while self.received.front().is_some_and(|r| r.0 <= start) {
            self.received.pop_front();
        }
    }
    /// Signals which looked like interrogations but were not decoded.
    pub fn reject(&mut self, signals: usize) {
        self.count(0, signals);
    }
    /// One entry per tenth of a second is enough for shares over the window.
    fn count(&mut self, messages: usize, rejected: usize) {
        match self.received.back_mut() {
            Some(r) if self.now - r.0 < 0.1 => {
                r.1 += messages;
                r.2 += rejected;
            }
            _ => self.received.push_back((self.now, messages, rejected)),
        }
    }
    /// Share of the signals of the window which were not decoded.
    pub fn rejected_share(&self) -> Option<f64> {
        let messages: usize = self.received.iter().map(|r| r.1).sum();
        let rejected: usize = self.received.iter().map(|r| r.2).sum();
        (rejected > 0).then(|| rejected as f64 / (messages + rejected) as f64)
    }
    /// Share of the addressed messages of the window whose address was heard on
    /// 1090 MHz or came more than once: uplink addresses have no other check.
    pub fn confirmed_share(&self) -> Option<f64> {
        let (mut confirmed, mut all) = (0, 0);
        for a in self.aircraft.values().chain(self.tcas.values()) {
            let n = self.recent(a).count();
            all += n;
            if a.total > 1 || a.heard() {
                confirmed += n;
            }
        }
        (all > 0).then(|| confirmed as f64 / all as f64)
    }
    pub fn panel(&self, panel: Panel) -> &BTreeMap<String, Activity> {
        match panel {
            Panel::Radars => &self.radars,
            Panel::Aircraft => &self.aircraft,
            Panel::Tcas => &self.tcas,
        }
    }
    pub fn ingest(&mut self, m: Message) {
        self.advance(m.time);
        // Recordings made before the receiver checked its alignment contain
        // misread frames reported as UF24.
        if m.uf >= 24 && m.known != Some(true) {
            self.reject(1);
            return;
        }
        self.total += 1;
        self.count(1, 0);
        if let Some(code) = &m.code {
            let row = self.radars.entry(code.clone()).or_default();
            if self.now - row.last >= self.settings.radar_ttl {
                *row = Activity::default();
            }
            row.observe(&m, self.now, true);
        } else {
            self.unattributed += 1;
        }
        if m.addressed() {
            let rows = if m.air_to_air() {
                &mut self.tcas
            } else {
                &mut self.aircraft
            };
            let row = rows.entry(m.address.clone()).or_default();
            if self.now - row.last >= self.settings.aircraft_ttl {
                *row = Activity::default();
            }
            row.observe(&m, self.now, false);
        }
    }
    pub fn denominator(&self) -> f64 {
        (self.now - self.start.unwrap_or(self.now))
            .max(1.)
            .min(self.settings.window)
    }
    pub fn recent<'a>(&'a self, a: &'a Activity) -> impl Iterator<Item = &'a Observation> {
        a.events
            .iter()
            .filter(|e| self.now - e.time < self.settings.window)
    }
    /// "5.0s" when a register is asked regularly, else the count in the window: "×7".
    pub fn request(
        &self,
        a: &Activity,
        bds: &str,
        code: Option<&str>,
        n: usize,
        panel: Panel,
    ) -> String {
        match a.recurrence(self.now, bds, code, panel.support()) {
            Some(r) => format!("{:.1}s", r.period),
            None => format!("×{n}"),
        }
    }
    /// Label and value pairs; an empty label continues the previous field.
    pub fn describe(&self, a: &Activity, panel: Panel) -> Vec<(String, String)> {
        let mut ufs = BTreeMap::<u8, usize>::new();
        let mut bds = BTreeMap::<String, usize>::new();
        let mut targets = BTreeSet::new();
        let mut known = BTreeSet::new();
        let mut per_code: BTreeMap<String, (usize, BTreeMap<String, usize>)> = BTreeMap::new();
        for e in self.recent(a) {
            *ufs.entry(e.uf).or_default() += 1;
            if let Some(code) = &e.code {
                let (n, registers) = per_code.entry(code.clone()).or_default();
                *n += 1;
                if let Some(b) = &e.bds {
                    *registers.entry(b.clone()).or_default() += 1;
                }
            }
            if let Some(target) = &e.address {
                targets.insert(target);
                if e.known {
                    known.insert(target);
                }
            }
            if let Some(b) = &e.bds {
                *bds.entry(b.clone()).or_default() += 1;
            }
        }
        let rate = |n: usize| format!("{:.2}", n as f64 / self.denominator());
        let mut fields: Vec<(String, String)> = vec![];
        let mut field = |label: &str, value: String| fields.push((label.to_owned(), value));
        field(
            "activity",
            format!(
                "{} msg/s over {:.0}s · {} since row appeared{}",
                rate(self.recent(a).count()),
                self.settings.window,
                a.total,
                if a.truncated {
                    " · capped: rates are lower bounds"
                } else {
                    ""
                }
            ),
        );
        if panel == Panel::Tcas {
            let sent = self.recent(a).filter(|e| e.sent).count();
            let received = self.recent(a).count() - sent;
            field(
                "tcas",
                format!("{sent} broadcasts sent · {received} interrogations received"),
            );
            if received > 0 {
                field(
                    "",
                    "the interrogating aircraft is not in the message".into(),
                );
            }
        }
        if panel == Panel::Radars {
            field(
                "aircraft",
                format!(
                    "{} candidate addresses, {} known",
                    targets.len(),
                    known.len()
                ),
            );
            if let Some(s) = a.scan(self.now) {
                field(
                    "scan",
                    format!(
                        "{}{:.3}s · {:.1} rpm{}",
                        if s.known { "" } else { "~" },
                        s.period,
                        60. / s.period,
                        if s.ambiguous {
                            " · ambiguous, possible missed scans"
                        } else {
                            ""
                        }
                    ),
                );
                field(
                    "",
                    format!(
                        "{} intervals on {} aircraft, IQR {:.3}s",
                        s.support, s.targets, s.iqr
                    ),
                );
            }
        }
        field(
            "uf",
            ufs.iter()
                .map(|(u, n)| format!("{u}×{n}"))
                .collect::<Vec<_>>()
                .join("  "),
        );
        if panel == Panel::Aircraft {
            for (code, (n, registers)) in per_code {
                let registers: Vec<_> = registers
                    .iter()
                    .map(|(b, n)| format!("BDS{b} {}", self.request(a, b, Some(&code), *n, panel)))
                    .collect();
                field(
                    &code,
                    if registers.is_empty() {
                        format!("{} msg/s", rate(n))
                    } else {
                        format!("{} msg/s · {}", rate(n), registers.join("  "))
                    },
                );
            }
        }
        for (b, n) in bds {
            let mut value = match a.recurrence(self.now, &b, None, panel.support()) {
                Some(r) => format!("every {:.2}s (n={}) · ×{n}", r.period, r.support),
                None => format!("×{n}"),
            };
            if panel == Panel::Radars {
                let count = self
                    .recent(a)
                    .filter(|e| e.bds.as_ref() == Some(&b))
                    .filter_map(|e| e.address.as_ref())
                    .collect::<BTreeSet<_>>()
                    .len();
                value.push_str(&format!(" · {count} aircraft"));
            }
            field(&format!("bds {b}"), value);
        }
        if let Some(m) = &a.latest {
            let observed = |key| match crate::schema::observation(&m.value, key).as_f64() {
                Some(v) => v.to_string(),
                None => "unknown".into(),
            };
            field(
                "latest",
                format!(
                    "UF{} · {}",
                    m.uf,
                    match m.known {
                        _ if m.uf == 11 => "all-call (not an aircraft)",
                        Some(true) => "known address",
                        Some(false) => "unverified address",
                        None => "address support unknown",
                    },
                ),
            );
            field(
                "",
                format!(
                    "rssi {} dB · confidence {}",
                    observed("rssi"),
                    observed("confidence")
                ),
            );
            field("frame", m.value["frame"].as_str().unwrap_or("").to_owned());
            match m.value["seen_1090"].as_bool() {
                Some(true) => field(
                    "1090",
                    format!(
                        "heard {}s before{}",
                        m.value["seen_1090_age"]
                            .as_f64()
                            .map_or("?".into(), |a| format!("{a:.1}")),
                        m.value["callsign"]
                            .as_str()
                            .map(|c| format!(" · {c}"))
                            .unwrap_or_default()
                    ),
                ),
                Some(false) => field(
                    "1090",
                    "not heard (candidate address, possibly a decoding error)".into(),
                ),
                None => (),
            }
            // Everything else in the event, without repeating the fields above.
            const SHOWN: [&str; 10] = [
                "timestamp",
                "frame",
                "uf",
                "rssi",
                "confidence",
                "metadata",
                "seen_1090",
                "seen_1090_age",
                "callsign",
                "known",
            ];
            let decoded: Vec<_> = m
                .value
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(k, v)| !SHOWN.contains(&k.as_str()) && !v.is_null())
                .map(|(k, v)| match v.as_str() {
                    Some(text) => format!("{k}={text}"),
                    None => format!("{k}={v}"),
                })
                .collect();
            field("decoded", decoded.join("  "));
        }
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    pub fn msg(t: f64, uf: u8, address: &str, code: &str) -> Message {
        Message::parse(json!({"timestamp":t,"uf":uf.to_string(),"icao24":address,"interrogator":code,"bds":"20","frame":"20970000b1c8a9"})).unwrap()
    }
    #[test]
    fn allcalls_and_acas_are_not_ground_targets() {
        let mut m = Model::new(Settings::default());
        m.ingest(msg(100., 11, "ffffff", "II3"));
        m.ingest(msg(101., 0, "abcdef", "II3"));
        assert!(m.aircraft.is_empty());
        assert_eq!(m.tcas.len(), 1);
        assert_eq!(m.radars["II3"].events.len(), 1);
        assert!(m.radars["II3"].events[0].address.is_none());
        assert_eq!(m.unattributed, 1);
    }
    #[test]
    fn tcas_broadcasts_name_their_sender_and_interrogations_their_target() {
        let mut m = Model::new(Settings::default());
        let frame = "8080000032000000394a0ba4bc00";
        // Current layout, then the one of October 2026 recordings.
        for value in [
            json!({"timestamp":100.,"uf":"16","kind":"acas_b","ap":"ffffff","icao24":"394a0b","address_role":"sender","frame":frame}),
            json!({"timestamp":101.,"uf":"16","kind":"acas_b","mid":"394a0b","icao24":"ffffff","frame":frame}),
            json!({"timestamp":102.,"uf":"16","kind":"resolution","mid":"394a0b","icao24":"3991ea","frame":frame}),
            json!({"timestamp":103.,"uf":"16","kind":"acas_b","ap":"e7ff6f","frame":frame}),
        ] {
            m.ingest(Message::parse(value).unwrap());
        }
        m.ingest(msg(104., 0, "3991ea", "II3"));
        m.ingest(msg(105., 4, "3991ea", "II3"));
        let sent = |a: &str| m.tcas[a].events.iter().filter(|e| e.sent).count();
        assert_eq!(m.tcas.len(), 2);
        assert_eq!((sent("394a0b"), m.tcas["394a0b"].events.len()), (2, 2));
        assert_eq!((sent("3991ea"), m.tcas["3991ea"].events.len()), (0, 2));
        assert_eq!(m.aircraft["3991ea"].events.len(), 1);
    }
    #[test]
    fn misread_frames_are_rejected_signals_and_shares_follow_the_window() {
        let mut m = Model::new(Settings::default());
        assert_eq!((m.rejected_share(), m.confirmed_share()), (None, None));
        for i in 0..3 {
            m.ingest(msg(100. + i as f64, 4, "abcdef", "II3"));
        }
        m.ingest(msg(103., 5, "123456", "II3"));
        m.ingest(msg(104., 24, "8d9697", ""));
        m.reject(3);
        assert_eq!((m.total, m.aircraft.len()), (4, 2));
        assert_eq!(m.rejected_share(), Some(0.5));
        assert_eq!(m.confirmed_share(), Some(0.75));
        m.advance(170.);
        assert_eq!((m.rejected_share(), m.confirmed_share()), (None, None));
    }
    #[test]
    fn register_requests_recur_per_aircraft_and_code() {
        let mut m = Model::new(Settings::default());
        let ask = |m: &mut Model, t: f64, address: &str, code: &str, bds: &str| {
            m.ingest(Message::parse(json!({"timestamp":t,"uf":"5","icao24":address,"interrogator":code,"bds":bds,"frame":"20970000b1c8a9"})).unwrap());
        };
        // As II3 on 28 October: BDS50 on every second visit; one visit is missed,
        // each request is repeated, and aircraft are not visited together.
        for i in 0..12 {
            let t = 100. + 5. * i as f64;
            for (k, address) in ["394a0b", "3991ea"].iter().enumerate() {
                let t = t + 1.3 * k as f64;
                if i != 5 {
                    ask(&mut m, t, address, "II3", "40");
                    ask(&mut m, t + 0.01, address, "II3", "40");
                }
                if i % 2 == 0 {
                    ask(&mut m, t + 0.02, address, "II3", "50");
                }
            }
        }
        // Another radar in between must not halve the period.
        ask(&mut m, 157.6, "394a0b", "II5", "40");
        let period = |a: &Activity, bds, n| {
            a.recurrence(m.now, bds, None, n)
                .map(|r| (r.period * 10.).round() / 10.)
        };
        assert_eq!(period(&m.radars["II3"], "40", 10), Some(5.));
        assert_eq!(period(&m.radars["II3"], "50", 10), Some(10.));
        assert_eq!(period(&m.aircraft["394a0b"], "40", 3), Some(5.));
        assert_eq!(
            m.aircraft["394a0b"].recurrence(m.now, "40", Some("II5"), 3),
            None
        );
        assert_eq!(period(&m.radars["II3"], "60", 1), None);
        let radar = &m.radars["II3"];
        assert_eq!(m.request(radar, "50", None, 12, Panel::Radars), "10.0s");
        assert_eq!(m.request(radar, "17", None, 2, Panel::Radars), "×2");
    }
    #[test]
    fn irregular_requests_have_no_recurrence() {
        let mut m = Model::new(Settings::default());
        let mut t = 100.;
        for gap in [2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 3.5, 5.5, 7.5, 2.5] {
            t += gap;
            m.ingest(msg(t, 4, "394a0b", "II0"));
        }
        assert_eq!(m.radars["II0"].recurrence(m.now, "20", None, 1), None);
    }
    #[test]
    fn silence_expires_rows_and_rates_use_capture_time() {
        let mut m = Model::new(Settings::default());
        m.ingest(msg(100., 4, "abcdef", "II3"));
        m.advance(130.);
        assert_eq!(m.denominator(), 30.);
        m.advance(161.);
        assert!(m.aircraft.is_empty());
        assert_eq!(m.recent(&m.radars["II3"]).count(), 0);
        m.advance(221.);
        assert!(m.radars.is_empty());
    }
    #[test]
    fn bursts_not_individual_messages_estimate_rotation() {
        let mut m = Model::new(Settings::default());
        for i in 0..30 {
            for (a, offset) in [("aaaaaa", 0.), ("bbbbbb", 0.3)] {
                for dt in [0., 0.01, 0.02] {
                    m.ingest(msg(100. + i as f64 * 4. + offset + dt, 4, a, "II3"));
                }
            }
        }
        let s = m.radars["II3"].scan(m.now).unwrap();
        assert!((s.period - 4.).abs() < 0.001);
        assert_eq!(s.support, 58);
        assert_eq!(s.targets, 2);
        assert!(!s.known);
        assert!(!s.ambiguous);
    }
    #[test]
    fn mixed_periods_are_ambiguous() {
        let mut m = Model::new(Settings::default());
        let mut events = vec![];
        for (a, period) in [("aaaaaa", 4.), ("bbbbbb", 8.)] {
            for i in 0..30 {
                events.push(msg(100. + i as f64 * period, 4, a, "II3"));
            }
        }
        events.sort_by(|a, b| a.time.total_cmp(&b.time));
        for e in events {
            m.ingest(e);
        }
        assert!(m.radars["II3"].scan(m.now).unwrap().ambiguous);
    }
    #[test]
    fn independently_known_scan_evidence_is_preferred() {
        let mut m = Model::new(Settings::default());
        let mut events = vec![];
        for (a, period, known) in [
            ("aaaaaa", 4., true),
            ("bbbbbb", 4., true),
            ("cccccc", 6., false),
        ] {
            for i in 0..30 {
                let mut e = msg(100. + i as f64 * period, 4, a, "II3");
                e.known = Some(known);
                events.push(e);
            }
        }
        events.sort_by(|a, b| a.time.total_cmp(&b.time));
        for e in events {
            m.ingest(e);
        }
        let s = m.radars["II3"].scan(m.now).unwrap();
        assert!(s.known);
        assert!((s.period - 4.).abs() < 0.001);
        assert_eq!(s.targets, 2);
    }
    #[test]
    fn exact_expiry_does_not_depend_on_background_tick_cadence() {
        let simulate = |step: f64| {
            let mut m = Model::new(Settings::default());
            for time in [100., 100.1, 160.11, 200., 260.2, 280.2] {
                if m.start.is_some() {
                    while m.now + step < time {
                        m.advance(m.now + step);
                    }
                }
                m.ingest(msg(time, 4, "abcdef", "II3"));
            }
            m.expire();
            (
                m.describe(&m.aircraft["abcdef"], Panel::Aircraft),
                m.describe(&m.radars["II3"], Panel::Radars),
            )
        };
        assert_eq!(simulate(0.01), simulate(3.));
    }
    #[test]
    fn bounded_event_history_warns_when_rates_are_lower_bounds() {
        let mut m = Model::new(Settings::default());
        for i in 0..MAX_EVENTS + 10 {
            m.ingest(msg(100. + i as f64 * 0.001, 4, "abcdef", "II3"));
        }
        assert_eq!(m.radars["II3"].events.len(), MAX_EVENTS);
        assert!(m.radars["II3"].truncated);
    }
    #[test]
    fn parser_rejects_legacy_and_preserves_unknown_support() {
        assert!(Message::parse(json!({"message":{"raw":"123"}})).is_err());
        assert_eq!(msg(1., 4, "abcdef", "invalid").known, None);
        assert!(msg(1., 4, "abcdef", "invalid").code.is_none());
    }
}
