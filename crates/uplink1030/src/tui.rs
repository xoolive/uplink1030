//! Responsive presentation and keyboard state; contains no receiver/DSP logic.
//! Colours, borders, key hints and column conventions follow jet1090's table.
use crate::activity::{Activity, Model, Panel};
use crate::reception::{Link, State};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    layout::{Alignment, Constraint, Layout, Margin, Rect},
    style::{palette::tailwind, Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Cell, Clear, HighlightSpacing, Padding, Paragraph, Row, Scrollbar,
        ScrollbarOrientation, ScrollbarState, Table, TableState,
    },
    Frame,
};
use rs1030::quality::Report;
use std::collections::{BTreeMap, BTreeSet};

const BACKGROUND: Color = tailwind::SLATE.c950;
const ALTERNATE: Color = tailwind::SLATE.c900;
const TEXT: Color = tailwind::SLATE.c200;
const MUTED: Color = tailwind::SLATE.c500;
const BORDER: Color = tailwind::SLATE.c600;
const ACCENT: Color = tailwind::CYAN.c400;
const HEADER: Color = tailwind::CYAN.c900;
const ACTIVE: Color = tailwind::AMBER.c400;
const SPACING: u16 = 2;
/// Borders, horizontal padding and the selection bar.
const FRAME_WIDTH: u16 = 5;
/// Borders and four lines.
const SOURCE_HEIGHT: u16 = 6;
/// Borders, header and one row.
const MIN_HEIGHT: u16 = 4;

#[derive(Default)]
pub struct Ui {
    focus: Panel,
    radars: Selection,
    aircraft: Selection,
    tcas: Selection,
    query: String,
    editing: bool,
    details: bool,
    detail_scroll: u16,
    help: bool,
    /// The source and its reception, above the tables.
    source: bool,
    radar_filter: Option<String>,
    /// The panels as last drawn, from top to bottom.
    areas: Vec<(Panel, Rect)>,
    /// The panel being resized, and the distance from the pointer to its edge.
    drag: Option<(Panel, i32)>,
}
/// Selection follows the identity of a row; nothing is selected until asked for,
/// so that an untouched table keeps showing its top rows.
#[derive(Default)]
struct Selection {
    key: Option<String>,
    table: TableState,
    by_recent: bool,
    height: Height,
}
/// The automatic height only grows, so that rows do not move with every arrival
/// or expiry; a height set with the mouse replaces it for good.
#[derive(Clone, Copy, Default)]
struct Height {
    grown: u16,
    fixed: Option<u16>,
}
impl Height {
    fn update(&mut self, needed: u16, limit: u16) -> u16 {
        self.grown = self.grown.max(needed.min(limit));
        self.fixed.unwrap_or(self.grown.min(limit))
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    None,
    Quit,
    Pause,
    Faster,
    Slower,
    Restart,
}
/// What the receiver is doing, shown in the bottom border.
pub struct Status<'a> {
    pub mode: &'a str,
    pub seconds: f64,
    /// Replay speed; None for a receiver.
    pub speed: Option<f64>,
    pub noise: Option<f64>,
    pub downlink: Option<String>,
    pub source: &'a str,
    pub link: Option<&'a Link>,
    pub report: Option<Report>,
    pub end: Option<End>,
}
/// Nothing more will come from the source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End {
    pub file: bool,
    pub restart: bool,
}
/// Rolling-window figures of one row.
struct Entry<'a> {
    key: &'a str,
    activity: &'a Activity,
    sites: Vec<String>,
    count: usize,
    sent: usize,
    all_calls: usize,
    addressed: usize,
    targets: usize,
    codes: BTreeSet<&'a str>,
    /// Interval between requests, or their count, by register.
    bds: BTreeMap<&'a str, String>,
}
#[derive(Clone, Copy, PartialEq)]
enum Column {
    Icao24,
    Callsign,
    Heard,
    Code,
    Count,
    Rate,
    Sent,
    Received,
    AllCalls,
    Addressed,
    Targets,
    Scan,
    Codes,
    Rssi,
    Last,
    /// One of `REGISTERS`.
    Bds(&'static str),
    OtherBds,
    Sites,
}
/// 98 % of the ground requests of eleven flights. The columns are fixed, so that
/// they do not move with the traffic; the last three also fit narrower terminals.
const REGISTERS: [&str; 6] = ["bds10", "bds17", "bds20", "bds40", "bds50", "bds60"];
impl Column {
    fn list(panel: Panel, width: u16) -> Vec<Self> {
        use Column::*;
        match panel {
            Panel::Radars if width < 70 => vec![Code, AllCalls, Addressed, Targets, Scan, Last],
            Panel::Radars => {
                let mut columns = vec![Code, Count, AllCalls, Addressed, Targets, Scan, Last];
                columns.extend(Self::registers(width));
                columns.push(Sites);
                columns
            }
            Panel::Aircraft if width < 70 => vec![Icao24, Count, Rate, Codes, Last],
            Panel::Aircraft => {
                let mut columns = vec![Icao24, Callsign, Heard, Count, Rate, Codes, Rssi, Last];
                columns.extend(Self::registers(width));
                columns
            }
            Panel::Tcas => vec![Icao24, Callsign, Heard, Sent, Received, Rssi, Last],
        }
    }
    fn registers(width: u16) -> Vec<Self> {
        let first = match width {
            ..100 => REGISTERS.len(),
            100..120 => 3,
            _ => 0,
        };
        let mut columns: Vec<_> = REGISTERS[first..].iter().map(|b| Self::Bds(b)).collect();
        if width >= 140 {
            columns.push(Self::OtherBds);
        }
        columns
    }
    /// The column of the default sort order.
    fn sorted(panel: Panel) -> Self {
        match panel {
            Panel::Tcas => Self::Sent,
            _ => Self::Count,
        }
    }
    fn header(self) -> &'static str {
        match self {
            Self::Icao24 => "icao24",
            Self::Callsign => "callsign",
            Self::Heard => "1090",
            Self::Code => "code",
            Self::Count => "count",
            Self::Rate => "msg/s",
            Self::Sent => "sent",
            Self::Received => "received",
            Self::AllCalls => "uf11/s",
            Self::Addressed => "addr/s",
            Self::Targets => "acft",
            Self::Scan => "scan",
            Self::Codes => "radars",
            Self::Rssi => "rssi",
            Self::Last => "last",
            Self::Bds(register) => register,
            Self::OtherBds => "other bds",
            Self::Sites => "sites?",
        }
    }
    /// None: takes the remaining width.
    fn width(self) -> Option<u16> {
        Some(match self {
            Self::Icao24 | Self::AllCalls | Self::Addressed | Self::Scan => 6,
            Self::Callsign | Self::Received | Self::Last => 8,
            Self::Heard | Self::Code | Self::Targets => 4,
            Self::Count | Self::Rate | Self::Sent | Self::Rssi => 5,
            Self::Codes => 14,
            Self::Bds(_) => 5,
            Self::OtherBds => 18,
            Self::Sites => return None,
        })
    }
    fn alignment(self) -> Alignment {
        match self {
            Self::Count
            | Self::Rate
            | Self::Sent
            | Self::Received
            | Self::AllCalls
            | Self::Addressed
            | Self::Targets
            | Self::Scan
            | Self::Rssi
            | Self::Bds(_)
            | Self::Last => Alignment::Right,
            Self::Heard => Alignment::Center,
            _ => Alignment::Left,
        }
    }
    fn cell(self, e: &Entry, model: &Model, width: usize) -> String {
        let rate = |n: usize| format!("{:.2}", n as f64 / model.denominator());
        // Like jet1090, blank cells mean nothing to report.
        let some_rate = |n: usize| if n == 0 { String::new() } else { rate(n) };
        let latest = e.activity.latest.as_ref();
        match self {
            Self::Icao24 | Self::Code => e.key.to_owned(),
            Self::Callsign => latest
                .and_then(|m| m.value["callsign"].as_str())
                .unwrap_or_default()
                .to_owned(),
            Self::Heard => if e.activity.heard() { "✓" } else { "" }.to_owned(),
            Self::Count => e.count.to_string(),
            Self::Rate => rate(e.count),
            Self::Sent if e.sent == 0 => String::new(),
            Self::Sent => e.sent.to_string(),
            Self::Received if e.sent == e.count => String::new(),
            Self::Received => (e.count - e.sent).to_string(),
            Self::AllCalls => some_rate(e.all_calls),
            Self::Addressed => some_rate(e.addressed),
            Self::Targets if e.targets == 0 => String::new(),
            Self::Targets => e.targets.to_string(),
            Self::Scan => e
                .activity
                .scan(model.now)
                .map(|s| {
                    format!(
                        "{}{:.2}{}",
                        if s.known { "" } else { "~" },
                        s.period,
                        if s.ambiguous { "?" } else { "" }
                    )
                })
                .unwrap_or_default(),
            Self::Codes => fit(e.codes.iter().map(|c| c.to_string()), " ", width),
            Self::Rssi => latest
                .and_then(|m| crate::schema::observation(&m.value, "rssi").as_f64())
                .map(|r| format!("{r:.1}"))
                .unwrap_or_default(),
            Self::Last => {
                let age = (model.now - e.activity.last).max(0.);
                if age > 5. {
                    format!("{age:.0}s ago")
                } else {
                    String::new()
                }
            }
            Self::Bds(register) => e.bds.get(&register[3..]).cloned().unwrap_or_default(),
            Self::OtherBds => fit(
                e.bds
                    .iter()
                    .filter(|(b, _)| !REGISTERS.iter().any(|r| r[3..] == ***b))
                    .map(|(b, asked)| format!("{b} {asked}")),
                "  ",
                width,
            ),
            Self::Sites => fit(e.sites.iter().map(|s| format!("{s}?")), ", ", width),
        }
    }
}

/// Join as many items as the width allows, then count the others: "Alpha?, Beta? +2".
fn fit(items: impl Iterator<Item = String>, separator: &str, width: usize) -> String {
    let items: Vec<_> = items.collect();
    for n in (1..=items.len()).rev() {
        let mut text = items[..n].join(separator);
        if n < items.len() {
            text.push_str(&format!(" +{}", items.len() - n));
        }
        if text.chars().count() <= width || n == 1 {
            return truncate(&text, width);
        }
    }
    String::new()
}
fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(width.saturating_sub(1)).collect();
    short.push('…');
    short
}
/// Word wrap, splitting words longer than a whole line.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let mut word: Vec<char> = word.chars().collect();
        let used = lines.last().unwrap().chars().count();
        if used > 0 && used + 1 + word.len() > width {
            lines.push(String::new());
        } else if used > 0 {
            lines.last_mut().unwrap().push(' ');
        }
        while word.len() > width {
            lines.last_mut().unwrap().extend(word.drain(..width));
            lines.push(String::new());
        }
        lines.last_mut().unwrap().extend(word);
    }
    lines
}
fn elapsed(seconds: f64) -> String {
    let s = seconds.max(0.) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}
fn block(focus: bool) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focus { ACCENT } else { BORDER }))
        .padding(Padding::symmetric(1, 0))
        .style(Style::new().fg(TEXT).bg(BACKGROUND))
}
fn title(text: String) -> Span<'static> {
    Span::styled(text, Style::new().fg(ACCENT).add_modifier(Modifier::BOLD))
}

impl Ui {
    /// Forget everything but the panel heights.
    pub fn reset(&mut self) {
        let heights = [self.radars.height, self.tcas.height];
        *self = Self::default();
        [self.radars.height, self.tcas.height] = heights;
    }
    /// Drag the border between two panels to resize the radars or TCAS; the
    /// aircraft take the rest. The wheel moves the selection, like the arrows.
    pub fn mouse(&mut self, event: MouseEvent) -> Option<KeyCode> {
        let row = i32::from(event.row);
        match event.kind {
            MouseEventKind::ScrollUp => return Some(KeyCode::Up),
            MouseEventKind::ScrollDown => return Some(KeyCode::Down),
            MouseEventKind::Down(MouseButton::Left) if !self.help => {
                self.drag = self.areas.windows(2).find_map(|pair| {
                    let [(upper, above), (lower, below)] = pair else {
                        return None;
                    };
                    let edge = i32::from(below.y);
                    let hit = (above.x..above.right()).contains(&event.column)
                        && (row == edge || row == edge - 1);
                    let resized = if *upper == Panel::Radars {
                        *upper
                    } else {
                        *lower
                    };
                    hit.then_some((resized, edge - row))
                });
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let (panel, offset) = self.drag?;
                let (first, last) = (self.areas.first()?.1, self.areas.last()?.1);
                let current = self.areas.iter().find(|a| a.0 == panel)?.1.height;
                let edge = row + offset;
                let height = if panel == Panel::Radars {
                    edge - i32::from(first.y)
                } else {
                    i32::from(last.bottom()) - edge
                };
                // Only the aircraft, or the panel below in small terminals, give way.
                let neighbour = self.areas.get(1)?.1.height;
                let limit = (current + neighbour).saturating_sub(MIN_HEIGHT);
                let height = height.clamp(MIN_HEIGHT.into(), limit.max(MIN_HEIGHT).into()) as u16;
                if height != current {
                    self.selection(panel).height.fixed = Some(height);
                }
            }
            MouseEventKind::Up(_) => self.drag = None,
            _ => (),
        }
        None
    }
    fn selection(&mut self, panel: Panel) -> &mut Selection {
        match panel {
            Panel::Radars => &mut self.radars,
            Panel::Aircraft => &mut self.aircraft,
            Panel::Tcas => &mut self.tcas,
        }
    }
    fn by_recent(&self, panel: Panel) -> bool {
        match panel {
            Panel::Radars => self.radars.by_recent,
            Panel::Aircraft => self.aircraft.by_recent,
            Panel::Tcas => self.tcas.by_recent,
        }
    }
    fn rows<'a>(
        &self,
        model: &'a Model,
        panel: Panel,
        names: &impl Fn(&str) -> Vec<String>,
    ) -> Vec<Entry<'a>> {
        let query = self.query.to_lowercase();
        let mut rows: Vec<_> = model
            .panel(panel)
            .iter()
            .filter_map(|(key, activity)| {
                let mut e = Entry {
                    key,
                    activity,
                    sites: if panel == Panel::Radars {
                        names(key)
                    } else {
                        vec![]
                    },
                    count: 0,
                    sent: 0,
                    all_calls: 0,
                    addressed: 0,
                    targets: 0,
                    codes: BTreeSet::new(),
                    bds: BTreeMap::new(),
                };
                let mut targets = BTreeSet::new();
                let mut bds = BTreeMap::<&str, usize>::new();
                for o in model.recent(activity) {
                    e.count += 1;
                    e.sent += usize::from(o.sent);
                    e.all_calls += usize::from(o.uf == 11);
                    e.codes.extend(o.code.as_deref());
                    if let Some(address) = &o.address {
                        e.addressed += 1;
                        targets.insert(address);
                    }
                    if let Some(b) = &o.bds {
                        *bds.entry(b).or_default() += 1;
                    }
                }
                e.targets = targets.len();
                e.bds = bds
                    .into_iter()
                    .map(|(b, n)| (b, model.request(activity, b, None, n, panel)))
                    .collect();
                let callsign = activity
                    .latest
                    .as_ref()
                    .and_then(|m| m.value["callsign"].as_str())
                    .unwrap_or_default();
                let found = [e.key, callsign]
                    .into_iter()
                    .chain(e.sites.iter().map(String::as_str))
                    .chain(e.codes.iter().copied())
                    .any(|s| s.to_lowercase().contains(&query));
                let linked = panel != Panel::Aircraft
                    || self
                        .radar_filter
                        .as_ref()
                        .is_none_or(|code| e.codes.contains(code.as_str()));
                (found && linked).then_some(e)
            })
            .collect();
        let recent = self.by_recent(panel);
        rows.sort_by(|a, b| {
            let count = b.sent.cmp(&a.sent).then(b.count.cmp(&a.count));
            let last = b.activity.last.total_cmp(&a.activity.last);
            let order = if recent {
                last.then(count)
            } else {
                count.then(last)
            };
            // II0 is shared by all radars without a code of their own: always first.
            let shared = |e: &Entry| panel == Panel::Radars && e.key == "II0";
            shared(b)
                .cmp(&shared(a))
                .then(order)
                .then_with(|| a.key.cmp(b.key))
        });
        rows
    }
    /// The selected row or, when nothing is selected yet, the first one.
    fn select_or_first(
        &mut self,
        model: &Model,
        panel: Panel,
        names: &impl Fn(&str) -> Vec<String>,
    ) -> Option<String> {
        if self.selection(panel).key.is_none() {
            let first = self
                .rows(model, panel, names)
                .first()
                .map(|e| e.key.to_owned());
            self.selection(panel).key = first;
        }
        self.selection(panel).key.clone()
    }
    pub fn key(
        &mut self,
        key: KeyEvent,
        model: &Model,
        names: &impl Fn(&str) -> Vec<String>,
        replay: bool,
        restart: bool,
    ) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        if self.editing {
            match key.code {
                KeyCode::Esc => {
                    self.query.clear();
                    self.editing = false;
                }
                KeyCode::Enter => self.editing = false,
                KeyCode::Backspace => {
                    self.query.pop();
                }
                KeyCode::Char(c) => self.query.push(c),
                _ => (),
            }
            return Action::None;
        }
        let code = match key.code {
            KeyCode::Char(c) => KeyCode::Char(c.to_ascii_lowercase()),
            code => code,
        };
        let focus = self.focus;
        match code {
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Esc if self.help => self.help = false,
            KeyCode::Esc if self.details => self.details = false,
            KeyCode::Esc if self.radar_filter.is_some() || !self.query.is_empty() => {
                self.radar_filter = None;
                self.query.clear();
            }
            KeyCode::Esc => return Action::Quit,
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = match (focus, code == KeyCode::Tab) {
                    (Panel::Radars, true) | (Panel::Tcas, false) => Panel::Aircraft,
                    (Panel::Aircraft, true) | (Panel::Radars, false) => Panel::Tcas,
                    (Panel::Tcas, true) | (Panel::Aircraft, false) => Panel::Radars,
                };
                self.detail_scroll = 0;
                if self.details {
                    self.select_or_first(model, self.focus, names);
                }
            }
            KeyCode::Char('i') => self.source = !self.source,
            KeyCode::Char('/') => self.editing = true,
            KeyCode::Char('s') => {
                let selection = self.selection(focus);
                selection.by_recent = !selection.by_recent;
            }
            KeyCode::Char('d') | KeyCode::Enter => {
                self.details = !self.details;
                self.detail_scroll = 0;
                if self.details {
                    self.select_or_first(model, focus, names);
                }
            }
            KeyCode::Char('?') => self.help = !self.help,
            KeyCode::Char('f') => {
                self.radar_filter = if self.radar_filter.is_some() {
                    None
                } else {
                    self.select_or_first(model, Panel::Radars, names)
                };
            }
            KeyCode::Home | KeyCode::Char('g') => {
                let selection = self.selection(focus);
                selection.key = None;
                selection.table = TableState::default();
                self.detail_scroll = 0;
                if self.details {
                    self.select_or_first(model, focus, names);
                }
            }
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::End
            | KeyCode::Char('k')
            | KeyCode::Char('j') => {
                let rows = self.rows(model, focus, names);
                let last = rows.len().saturating_sub(1);
                let current = self.selection(focus).key.clone();
                let position = current.and_then(|k| rows.iter().position(|r| r.key == k));
                let next = match (code, position) {
                    (KeyCode::End, _) => last,
                    (_, None) => 0,
                    (KeyCode::Up | KeyCode::Char('k'), Some(i)) => i.saturating_sub(1),
                    (_, Some(i)) => (i + 1).min(last),
                };
                self.selection(focus).key = rows.get(next).map(|r| r.key.to_owned());
                self.detail_scroll = 0;
            }
            KeyCode::PageUp => self.detail_scroll = self.detail_scroll.saturating_sub(5),
            KeyCode::PageDown => self.detail_scroll = self.detail_scroll.saturating_add(5),
            KeyCode::Char(' ') if replay => return Action::Pause,
            KeyCode::Char('+') | KeyCode::Char('=') if replay => return Action::Faster,
            KeyCode::Char('-') if replay => return Action::Slower,
            KeyCode::Char('r') if restart => return Action::Restart,
            _ => (),
        }
        Action::None
    }
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        model: &Model,
        status: &Status,
        names: &impl Fn(&str) -> Vec<String>,
        hints: &impl Fn(&str) -> Vec<String>,
    ) {
        let area = frame.area();
        frame.render_widget(Block::new().style(Style::new().bg(BACKGROUND)), area);
        let [main, footer] =
            Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
        let main = if self.source {
            let height = SOURCE_HEIGHT.min(main.height / 2);
            let [source, rest] =
                Layout::vertical([Constraint::Length(height), Constraint::Min(0)]).areas(main);
            render_source(frame, source, status);
            rest
        } else {
            main
        };
        let (tables, detail) = if self.details && area.width >= 140 && area.height >= 18 {
            let [left, right] =
                Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)])
                    .areas(main);
            (Some(left), Some(right))
        } else if self.details && area.height >= 30 {
            let [top, bottom] =
                Layout::vertical([Constraint::Min(8), Constraint::Length(12)]).areas(main);
            (Some(top), Some(bottom))
        } else if self.details {
            (None, Some(main))
        } else {
            (Some(main), None)
        };
        self.areas.clear();
        if let Some(tables) = tables {
            let focus = self.focus;
            // As tall as the rows need, within a share of the screen and what is
            // left by the panels above, keeping room for one more.
            let mut height = |panel, share: u16, taken: u16| {
                let rows = self.rows(model, panel, names).len().max(1) as u16;
                let limit = (tables.height * share / 100).max(MIN_HEIGHT);
                let height = self
                    .selection(panel)
                    .height
                    .update(rows.saturating_add(3), limit);
                height.min(tables.height.saturating_sub(taken + MIN_HEIGHT))
            };
            use Panel::{Aircraft, Radars, Tcas};
            let (panels, heights) = if tables.height >= 28 {
                let radars = height(Radars, 20, MIN_HEIGHT);
                let tcas = height(Tcas, 35, radars);
                (
                    vec![Radars, Aircraft, Tcas],
                    vec![
                        Constraint::Length(radars),
                        Constraint::Min(0),
                        Constraint::Length(tcas),
                    ],
                )
            } else if tables.height >= 16 {
                let other = if focus == Tcas { Tcas } else { Aircraft };
                let radars = height(Radars, 20, 0);
                (
                    vec![Radars, other],
                    vec![Constraint::Length(radars), Constraint::Min(0)],
                )
            } else {
                (vec![focus], vec![Constraint::Min(0)])
            };
            let areas = Layout::vertical(heights).split(tables);
            self.areas = panels.iter().copied().zip(areas.iter().copied()).collect();
            for (i, panel) in panels.iter().enumerate() {
                let status = (i + 1 == panels.len()).then_some(status);
                self.table(frame, areas[i], model, *panel, names, status);
            }
        }
        if let Some(rect) = detail {
            self.detail(frame, rect, model, hints);
        }
        self.footer(frame, footer, status, model.total);
        if self.help {
            render_help(frame, area);
        }
    }
    fn footer(&self, frame: &mut Frame, area: Rect, status: &Status, total: usize) {
        if let (Some(end), false) = (status.end, self.editing) {
            let mut text = format!(
                "{} after {}, {total} messages",
                if end.file {
                    "End of file"
                } else {
                    "Source ended"
                },
                elapsed(status.seconds)
            );
            if end.restart {
                text.push_str(" | (R) play again");
            }
            text.push_str(" | (Q) quit");
            frame.render_widget(
                Paragraph::new(text)
                    .style(
                        Style::new()
                            .fg(BACKGROUND)
                            .bg(ACTIVE)
                            .add_modifier(Modifier::BOLD),
                    )
                    .centered(),
                area,
            );
            return;
        }
        let replay = status.speed.is_some();
        let controls = if self.editing {
            format!("Search (Esc to cancel, Enter to lock): {}", self.query)
        } else if area.width >= 160 && replay {
            "(Esc/Q) quit | (↑/K) up | (↓/J) down | (⤒/G) top | (Tab) panel | (Enter) details | (/) search | (S) sort | (F) link | (Space) pause | (+/-) speed | (?) help".into()
        } else if area.width >= 140 {
            "(Esc/Q) quit | (↑/K) up | (↓/J) down | (⤒/G) top | (Tab) panel | (Enter) details | (/) search | (S) sort | (F) link | (I) source | (?) help".into()
        } else if area.width >= 124 {
            "(Esc/Q) quit | (↑/K) up | (↓/J) down | (⤒/G) top | (Tab) panel | (Enter) details | (/) search | (S) sort | (F) link | (?) help".into()
        } else {
            "(Q) quit | (↑↓) move | (Tab) panel | (Enter) details | (/) search | (?) help".into()
        };
        frame.render_widget(
            Paragraph::new(controls)
                .style(Style::new().fg(TEXT).bg(BACKGROUND))
                .centered(),
            area,
        );
    }
    fn detail(
        &mut self,
        frame: &mut Frame,
        rect: Rect,
        model: &Model,
        hints: &impl Fn(&str) -> Vec<String>,
    ) {
        const LABEL: usize = 10;
        let panel = self.focus;
        let key = self.selection(panel).key.clone().unwrap_or_default();
        let mut fields = match model.panel(panel).get(&key) {
            Some(a) => model.describe(a, panel),
            None => vec![(String::new(), "No recent activity for this row.".to_owned())],
        };
        if panel == Panel::Radars {
            for hint in hints(&key) {
                for (i, part) in hint
                    .split('\n')
                    .flat_map(|line| line.split(" | "))
                    .filter(|part| *part != "validity null..null")
                    .enumerate()
                {
                    let label = if i == 0 { "site?" } else { "" };
                    fields.push((label.to_owned(), part.to_owned()));
                }
            }
        }
        let width = (rect.width as usize).saturating_sub(4 + LABEL);
        let lines: Vec<Line> = fields
            .iter()
            .flat_map(|(label, value)| {
                wrap(value, width).into_iter().enumerate().map(|(i, text)| {
                    let label = if i == 0 { label.as_str() } else { "" };
                    Line::from(vec![
                        Span::styled(format!("{label:<LABEL$}"), Style::new().fg(ACCENT)),
                        Span::raw(text),
                    ])
                })
            })
            .collect();
        let hidden = (lines.len() as u16).saturating_sub(rect.height.saturating_sub(2));
        self.detail_scroll = self.detail_scroll.min(hidden);
        let mut block = block(false).title(title(format!(
            " {} {key} ",
            match panel {
                Panel::Radars => "radar",
                Panel::Aircraft => "aircraft",
                Panel::Tcas => "tcas",
            }
        )));
        if hidden > 0 {
            block = block.title_bottom(
                Line::styled(" (PgUp/PgDn) scroll ", Style::new().fg(MUTED)).right_aligned(),
            );
        }
        frame.render_widget(
            Paragraph::new(lines)
                .scroll((self.detail_scroll, 0))
                .block(block),
            rect,
        );
    }
    fn table(
        &mut self,
        frame: &mut Frame,
        rect: Rect,
        model: &Model,
        panel: Panel,
        names: &impl Fn(&str) -> Vec<String>,
        status: Option<&Status>,
    ) {
        if rect.width < 48 || rect.height < 4 {
            frame.render_widget(
                Paragraph::new("Enlarge terminal").style(Style::new().fg(MUTED)),
                rect,
            );
            return;
        }
        let rows = self.rows(model, panel, names);
        let size = rows.len();
        let focus = self.focus == panel;
        let recent = self.by_recent(panel);
        let columns = Column::list(panel, rect.width);
        let fixed: u16 = columns.iter().filter_map(|c| c.width()).sum();
        let remaining = rect
            .width
            .saturating_sub(FRAME_WIDTH + fixed + SPACING * (columns.len() as u16 - 1));
        let header = columns.iter().map(|c| {
            let sorted = *c
                == if recent {
                    Column::Last
                } else {
                    Column::sorted(panel)
                };
            Cell::from(Line::from(c.header()).alignment(c.alignment()))
                .style(Style::new().fg(if sorted { ACTIVE } else { TEXT }))
        });
        let table = Table::new(
            rows.iter().enumerate().map(|(i, e)| {
                // An address decoded once and never heard on 1090 is often a decoding error.
                let weak = panel != Panel::Radars && e.activity.total < 2 && !e.activity.heard();
                Row::new(columns.iter().map(|c| {
                    let text = c.cell(e, model, c.width().unwrap_or(remaining).into());
                    Cell::from(Line::from(text).alignment(c.alignment()))
                }))
                .style(
                    Style::new()
                        .fg(if weak { MUTED } else { TEXT })
                        .bg(if i % 2 == 0 { BACKGROUND } else { ALTERNATE }),
                )
            }),
            columns
                .iter()
                .map(|c| c.width().map_or(Constraint::Fill(1), Constraint::Length)),
        )
        .column_spacing(SPACING)
        .header(Row::new(header).style(Style::new().bg(HEADER).add_modifier(Modifier::BOLD)))
        .row_highlight_style(if focus {
            Style::new().fg(ACCENT).add_modifier(Modifier::REVERSED)
        } else {
            Style::new().fg(ACCENT)
        })
        .highlight_symbol("█")
        .highlight_spacing(HighlightSpacing::Always);

        let mut block = block(focus);
        let size_title = match (panel, size) {
            (Panel::Radars, 1) => "1 radar".into(),
            (Panel::Radars, _) => format!("{size} radars"),
            (Panel::Aircraft, _) => format!("{size} aircraft interrogated by radars"),
            (Panel::Tcas, _) => format!("{size} aircraft on tcas"),
        };
        let size_title = match status {
            Some(_) => format!(" {size_title} · uplink1030 "),
            None => format!(" {size_title} "),
        };
        if let Some(status) = status {
            let room = rect
                .width
                .saturating_sub(size_title.chars().count() as u16 + 4)
                .into();
            block = block.title_bottom(status_line(status, model, room));
        }
        block = block.title_bottom(Line::from(title(size_title)).right_aligned());
        let mut filters = vec![];
        if !self.query.is_empty() {
            filters.push(format!("/{}", self.query));
        }
        if let (Panel::Aircraft, Some(code)) = (panel, &self.radar_filter) {
            filters.push(format!("interrogated by {code}"));
        }
        if !filters.is_empty() {
            block = block.title(Span::styled(
                format!(" {} ", filters.join(" · ")),
                Style::new().fg(ACTIVE),
            ));
        }

        let selection = self.selection(panel);
        let position = selection
            .key
            .as_ref()
            .and_then(|k| rows.iter().position(|r| r.key == k));
        if position.is_none() {
            // The row expired or was filtered out: do not jump to another identity.
            selection.table = TableState::default();
        }
        selection.table.select(position);
        frame.render_stateful_widget(table.block(block), rect, &mut selection.table);
        let visible = usize::from(rect.height.saturating_sub(3));
        if size > visible {
            let mut state =
                ScrollbarState::new(size - visible + 1).position(selection.table.offset());
            frame.render_stateful_widget(
                Scrollbar::new(ScrollbarOrientation::VerticalRight)
                    .begin_symbol(None)
                    .end_symbol(None)
                    .style(Style::new().fg(BORDER)),
                rect.inner(Margin {
                    vertical: 1,
                    horizontal: 0,
                }),
                &mut state,
            );
        }
        if model.total == 0 && panel != Panel::Radars {
            frame.render_widget(
                Paragraph::new("Waiting for interrogations…").style(Style::new().fg(MUTED)),
                Rect::new(rect.x + 3, rect.y + 2, rect.width - 6, 1),
            );
        }
    }
}

fn status_line(status: &Status, model: &Model, width: usize) -> Line<'static> {
    let color = match status.mode {
        "receiving" => tailwind::GREEN.c400,
        "paused" | "reconnecting" => tailwind::YELLOW.c400,
        "redis wait" => tailwind::RED.c400,
        "ended" => ACTIVE,
        _ => ACCENT,
    };
    let mode = match status.speed {
        Some(speed) if status.end.is_none() => format!(" ● {} ×{speed}", status.mode),
        _ => format!(" ● {}", status.mode),
    };
    let mut parts = vec![elapsed(status.seconds), format!("{} msgs", model.total)];
    if let Some(link) = status.link.filter(|l| l.state == State::Reconnecting) {
        parts.insert(0, retry(link));
        parts.extend(link.failure.as_ref().map(|f| truncate(&f.message, 60)));
    }
    if let Some(report) = &status.report {
        // Only what calls for a remedy; the rest is in the source panel.
        if let Some((_, recent)) = report.lost.filter(|l| l.1 >= LOSS) {
            parts.push(format!("{:.1}% lost", 100. * recent));
        }
        if report.clipped >= CLIPPING {
            parts.push(format!("{:.1}% saturated", 100. * report.clipped));
        }
    }
    if model.now - model.start.unwrap_or(model.now) < model.settings.window {
        parts.push("warming up".into());
    }
    if let Some(noise) = status.noise {
        parts.push(format!("noise {noise:.0} dB"));
    }
    let percent = |share: f64| format!("{:.0}%", 100. * share);
    if let Some(share) = model.rejected_share() {
        parts.push(format!("{} undecoded", percent(share)));
    }
    if let Some(share) = model.confirmed_share() {
        parts.push(format!("{} confirmed", percent(share)));
    }
    parts.extend(status.downlink.clone());
    if !status.source.is_empty() {
        parts.push(status.source.to_owned());
    }
    // Whole items only, most useful first.
    let mut text = String::new();
    for part in parts {
        if mode.chars().count() + text.chars().count() + part.chars().count() + 3 > width {
            break;
        }
        text.push_str(&format!(" · {part}"));
    }
    text.push(' ');
    Line::from(vec![
        Span::styled(mode, Style::new().fg(color)),
        Span::styled(text, Style::new().fg(tailwind::SLATE.c400)),
    ])
}

/// Shares of samples lost, and saturated, worth a warning.
const LOSS: f64 = 0.001;
const CLIPPING: f64 = 0.001;

fn retry(link: &Link) -> String {
    let wait = link.retry_at.map_or(0., |at| {
        at.saturating_duration_since(std::time::Instant::now())
            .as_secs_f64()
    });
    format!("retry in {wait:.0} s")
}

fn render_source(frame: &mut Frame, area: Rect, status: &Status) {
    let line = |label: &str, text: String, warn: bool| {
        Line::from(vec![
            Span::styled(format!("{label:<10}"), Style::new().fg(ACCENT)),
            Span::styled(text, Style::new().fg(if warn { ACTIVE } else { TEXT })),
        ])
    };
    let mut state = status.mode.to_owned();
    let mut error = "none".to_owned();
    if let Some(link) = status.link {
        if status.end.is_none() {
            state.push_str(&format!(
                " for {}",
                elapsed(link.since.elapsed().as_secs_f64())
            ));
        }
        if link.state == State::Reconnecting {
            state.push_str(&format!(", {}", retry(link)));
        }
        if link.losses > 0 {
            state.push_str(&format!(" · lost {}×", link.losses));
        }
        if let Some(last) = &link.failure {
            error = format!("{} {}", last.time, last.message);
            if last.count > 1 {
                error.push_str(&format!(" (×{})", last.count));
            }
        }
    }
    let (mut levels, mut flow) = (vec![], vec![]);
    let (mut saturated, mut late) = (false, false);
    if let Some(noise) = status.noise {
        levels.push(format!("noise {noise:.1} dB"));
    }
    if let Some(report) = &status.report {
        if let Some([low, median, high]) = report.levels {
            levels.push(format!("messages {median:.1} dB ({low:.1} to {high:.1})"));
            if let Some(noise) = status.noise {
                levels.push(format!("{:.1} dB above noise", median - noise));
            }
        }
        saturated = report.clipped >= CLIPPING;
        levels.push(format!("{:.2}% saturated", 100. * report.clipped));
        flow.push(format!("{} MS/s", report.sample_rate / 1e6));
        flow.push(format!("load {:.0}%", 100. * report.load));
        late = report.load >= 0.9;
        if let Some((total, recent)) = report.lost {
            late |= recent >= LOSS;
            flow.push(format!(
                "{total:.1} s lost since connected, {:.1}% lately",
                100. * recent
            ));
        }
    }
    let join = |parts: Vec<String>| {
        if parts.is_empty() {
            "not measured".into()
        } else {
            parts.join(" · ")
        }
    };
    let reconnecting = status.link.is_some_and(|l| l.state == State::Reconnecting);
    frame.render_widget(
        Paragraph::new(vec![
            line("state", state, reconnecting),
            line("error", error, reconnecting),
            line("levels", join(levels), saturated),
            line("samples", join(flow), late),
        ])
        .block(block(false).title(title(format!(" {} (I) hide ", status.source)))),
        area,
    );
}

fn render_help(frame: &mut Frame, area: Rect) {
    const HELP: &[(&str, &str)] = &[
        ("Tab", "next panel: radars, aircraft they interrogate, TCAS"),
        ("↑/K ↓/J", "select a row; the selection follows its identity"),
        ("⤒/G End", "back to the top without selection / last row"),
        ("Enter/D", "details of the selected row; PgUp/PgDn to scroll"),
        ("/", "search address, callsign, code or site"),
        ("S", "sort the panel by count (TCAS: sent) or by last message"),
        ("F", "only show aircraft interrogated by the selected radar"),
        ("I", "the source: connection, last error, signal levels, lost samples"),
        ("Space", "replay: pause; +/- speed, R restart"),
        ("Esc", "close details, then filters, then quit"),
        ("mouse", "drag a border between panels to set their height; the wheel moves the selection"),
        ("", ""),
        ("count", "messages in the trailing window, as all rates"),
        ("1090", "✓ address heard on 1090 MHz before the interrogation"),
        ("acft", "distinct candidate addresses, not verified aircraft"),
        ("scan", "seconds between bursts on a same aircraft; ~ from unverified addresses, ? mixed periods or single aircraft"),
        ("bds40", "BDS 4,0 requests: 5.0s, every 5 s to the same aircraft; ×7, seven in the window with no regular interval yet"),
        ("sites?", "catalogue hypotheses: codes are reused, a code alone does not identify a radar"),
        ("sent", "TCAS broadcasts, the only messages which name their sender"),
        ("received", "interrogated by the TCAS of another, unnamed aircraft"),
        ("undecoded", "signals modulated like interrogations but with no valid frame: collisions, saturation, other modulations"),
        ("confirmed", "messages whose address was heard on 1090 or came again"),
        ("saturated", "share of samples at full scale: lower the gain"),
        ("load", "computing time over signal time, last 10 s; near 100%, samples get lost"),
        ("dimmed", "address decoded once, never heard on 1090"),
    ];
    const LABEL: usize = 11;
    let width = area.width.saturating_sub(4).min(78);
    let lines: Vec<Line> = HELP
        .iter()
        .flat_map(|(label, text)| {
            wrap(text, usize::from(width).saturating_sub(4 + LABEL))
                .into_iter()
                .enumerate()
                .map(|(i, text)| {
                    let label = if i == 0 { *label } else { "" };
                    Line::from(vec![
                        Span::styled(format!("{label:<LABEL$}"), Style::new().fg(ACCENT)),
                        Span::raw(text),
                    ])
                })
        })
        .collect();
    let height = (lines.len() as u16 + 2).min(area.height);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(lines).block(block(true).title(title(" Help (?) hide ".into()))),
        rect,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Message, Settings};
    use ratatui::{backend::TestBackend, Terminal};
    use serde_json::json;
    fn status(mode: &str) -> Status<'_> {
        Status {
            mode,
            seconds: 3725.,
            speed: None,
            noise: Some(-61.7),
            downlink: Some("1090 1 aircraft".into()),
            source: "recording.jsonl",
            link: None,
            report: None,
            end: None,
        }
    }
    fn no_names(_: &str) -> Vec<String> {
        vec![]
    }
    fn no_hints(_: &str) -> Vec<String> {
        vec![]
    }
    fn press(ui: &mut Ui, model: &Model, code: KeyCode) -> Action {
        ui.key(
            KeyEvent::new(code, KeyModifiers::NONE),
            model,
            &no_names,
            false,
            false,
        )
    }
    fn render(
        ui: &mut Ui,
        model: &Model,
        (w, h): (u16, u16),
        names: &impl Fn(&str) -> Vec<String>,
    ) -> Vec<String> {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| ui.draw(f, model, &status("receiving"), names, &no_hints))
            .unwrap();
        let buffer = t.backend().buffer();
        (0..h)
            .map(|y| (0..w).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }
    fn ingest(model: &mut Model, time: f64, address: &str, code: &str) {
        model.ingest(Message::parse(json!({"timestamp":time,"uf":"4","icao24":address,"interrogator":code,"bds":"20","frame":"20970000b1c8a9"})).unwrap());
    }
    fn fixture() -> Model {
        let mut m = Model::new(Settings::default());
        for i in 0..100 {
            ingest(&mut m, 100. + i as f64 * 0.1, &format!("{i:06x}"), "II3");
        }
        m
    }
    #[test]
    fn the_source_panel_tells_what_the_device_does() {
        let (model, mut ui) = (fixture(), Ui::default());
        press(&mut ui, &model, KeyCode::Char('i'));
        let mut link = Link::new();
        let mut draw = |link: &Link, clipped, lost| -> String {
            let status = Status {
                link: Some(link),
                source: "airspy://0",
                report: Some(Report {
                    sample_rate: 10e6,
                    levels: Some([-38., -30., -12.]),
                    clipped,
                    load: 0.39,
                    lost: Some(lost),
                }),
                ..status(link.name())
            };
            let mut t = Terminal::new(TestBackend::new(160, 40)).unwrap();
            t.draw(|f| ui.draw(f, &model, &status, &no_names, &no_hints))
                .unwrap();
            let buffer = t.backend().buffer();
            buffer.content().iter().map(|c| c.symbol()).collect()
        };
        link.received();
        let text = draw(&link, 0., (0.1, 0.));
        for part in [
            "airspy://0 (I) hide",
            "receiving for 00:00:00",
            "noise -61.7 dB · messages -30.0 dB (-38.0 to -12.0) · 31.7 dB above noise · 0.00% saturated",
            "10 MS/s · load 39% · 0.1 s lost since connected, 0.0% lately",
        ] {
            assert!(text.contains(part), "{part}");
        }
        assert!(!text.contains("0.0% lost"), "no warning without a loss");
        link.failed("device unplugged".into());
        let text = draw(&link, 0.02, (3., 0.05));
        for part in [
            "● reconnecting · retry in 1 s",
            "lost 1×",
            "device unplugged",
            "5.0% lost · 2.0% saturated",
        ] {
            assert!(text.contains(part), "{part}");
        }
        press(&mut ui, &model, KeyCode::Char('I'));
        assert!(!ui.source);
    }
    #[test]
    fn panels_default_to_count_and_sort_independently() {
        let mut model = Model::new(Settings::default());
        ingest(&mut model, 100., "aaaaaa", "II3");
        ingest(&mut model, 101., "aaaaaa", "II3");
        ingest(&mut model, 102., "bbbbbb", "II4");
        let mut ui = Ui::default();
        let first = |ui: &Ui, panel| ui.rows(&model, panel, &no_names)[0].key.to_owned();
        assert_eq!(ui.rows(&model, Panel::Aircraft, &no_names)[0].count, 2);
        assert_eq!(
            (first(&ui, Panel::Radars), first(&ui, Panel::Aircraft)),
            ("II3".into(), "aaaaaa".into())
        );
        ui.focus = Panel::Aircraft;
        press(&mut ui, &model, KeyCode::Char('s'));
        assert_eq!(
            (first(&ui, Panel::Radars), first(&ui, Panel::Aircraft)),
            ("II3".into(), "bbbbbb".into())
        );
        ui.focus = Panel::Radars;
        press(&mut ui, &model, KeyCode::Char('S'));
        assert_eq!(
            (first(&ui, Panel::Radars), first(&ui, Panel::Aircraft)),
            ("II4".into(), "bbbbbb".into())
        );
    }
    #[test]
    fn ii0_stays_first_whatever_the_sort_order() {
        let mut model = Model::new(Settings::default());
        ingest(&mut model, 100., "aaaaaa", "II0");
        ingest(&mut model, 101., "aaaaaa", "SI12");
        ingest(&mut model, 102., "aaaaaa", "SI12");
        let mut ui = Ui::default();
        for _ in 0..2 {
            let rows = ui.rows(&model, Panel::Radars, &no_names);
            assert_eq!((rows[0].key, rows[1].key), ("II0", "SI12"));
            press(&mut ui, &model, KeyCode::Char('s'));
        }
    }
    #[test]
    fn end_of_file_is_announced_and_offers_a_restart_only_when_possible() {
        let model = fixture();
        let mut ui = Ui::default();
        let mut footer = |file, restart| -> String {
            let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
            let status = Status {
                end: Some(End { file, restart }),
                ..status("ended")
            };
            t.draw(|f| ui.draw(f, &model, &status, &no_names, &no_hints))
                .unwrap();
            let buffer = t.backend().buffer();
            (0..80).map(|x| buffer[(x, 23)].symbol()).collect()
        };
        let text = footer(true, true);
        assert!(text.contains("End of file after 01:02:05, 100 messages | (R) play again"));
        let text = footer(false, false);
        assert!(text.contains("Source ended") && !text.contains("(R)"));
        let mut press_r = |restart| {
            ui.key(
                KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE),
                &model,
                &no_names,
                false,
                restart,
            )
        };
        assert_eq!(press_r(false), Action::None);
        assert_eq!(press_r(true), Action::Restart);
    }
    #[test]
    fn candidate_sites_share_one_line_and_all_are_searchable() {
        let model = fixture();
        let mut ui = Ui::default();
        let names = |_: &str| vec!["Alpha".to_owned(), "Beta".to_owned()];
        let lines = render(&mut ui, &model, (100, 24), &names);
        assert!(lines.iter().any(|l| l.contains("Alpha?, Beta?")));
        ui.query = "beta".into();
        assert_eq!(ui.rows(&model, Panel::Radars, &names).len(), 1);
    }
    #[test]
    fn lists_that_do_not_fit_say_how_many_are_missing() {
        let items = || ["Alpha", "Beta", "Gamma"].into_iter().map(str::to_owned);
        assert_eq!(fit(items(), ", ", 40), "Alpha, Beta, Gamma");
        assert_eq!(fit(items(), ", ", 15), "Alpha, Beta +1");
        assert_eq!(fit(items(), ", ", 9), "Alpha +2");
        assert_eq!(fit(items(), ", ", 5), "Alph…");
        assert_eq!(fit(std::iter::empty(), ", ", 5), "");
        assert_eq!(wrap("ab cdefghij k", 4), ["ab", "cdef", "ghij", "k"]);
    }
    #[test]
    fn aircraft_heard_on_1090_are_marked_with_their_callsign() {
        let mut model = Model::new(Settings::default());
        model.ingest(Message::parse(json!({"timestamp":100.,"uf":"4","icao24":"4ca242","interrogator":"II3","frame":"20970000b1c8a9","seen_1090":true,"seen_1090_age":3.2,"callsign":"RYR67RW"})).unwrap());
        model.ingest(Message::parse(json!({"timestamp":100.5,"uf":"4","icao24":"abcdef","interrogator":"II3","frame":"20970000b1c8a9","seen_1090":false})).unwrap());
        assert_eq!(
            model.aircraft["4ca242"].latest.as_ref().unwrap().known,
            Some(true)
        );
        assert_eq!(
            model.aircraft["abcdef"].latest.as_ref().unwrap().known,
            Some(false)
        );
        let mut ui = Ui::default();
        let lines = render(&mut ui, &model, (140, 30), &no_names);
        let row = |address: &str| lines.iter().find(|l| l.contains(address)).unwrap();
        assert!(row("4ca242").contains("RYR67RW") && row("4ca242").contains('✓'));
        assert!(!row("abcdef").contains('✓'));
        let border = lines.iter().find(|l| l.contains("● receiving")).unwrap();
        for expected in [
            "01:02:05",
            "2 msgs",
            "1090 1 aircraft",
            "noise -62 dB",
            "0 aircraft on tcas · uplink1030",
        ] {
            assert!(border.contains(expected), "missing {expected}: {border}");
        }
        ui.query = "ryr".into();
        assert_eq!(ui.rows(&model, Panel::Aircraft, &no_names).len(), 1);
    }
    #[test]
    fn code_search_and_explicit_radar_link_keep_aircraft_visible() {
        let m = fixture();
        let mut ui = Ui {
            query: "II3".into(),
            radar_filter: Some("II3".into()),
            ..Ui::default()
        };
        assert_eq!(ui.rows(&m, Panel::Aircraft, &no_names).len(), 100);
        ui.radar_filter = Some("II4".into());
        assert!(ui.rows(&m, Panel::Aircraft, &no_names).is_empty());
        assert_eq!(m.total, 100);
    }
    #[test]
    fn untouched_table_stays_at_the_top_and_selection_follows_identity() {
        let mut m = fixture();
        let mut ui = Ui {
            focus: Panel::Aircraft,
            ..Ui::default()
        };
        let size = (80, 24);
        render(&mut ui, &m, size, &no_names);
        assert_eq!(ui.aircraft.key, None);
        press(&mut ui, &m, KeyCode::Down);
        let selected = ui.aircraft.key.clone().unwrap();
        for i in 0..99 {
            if format!("{i:06x}") != selected {
                ingest(&mut m, 111., &format!("{i:06x}"), "II3");
            }
        }
        let lines = render(&mut ui, &m, size, &no_names);
        assert_eq!(ui.aircraft.key.as_ref(), Some(&selected));
        assert!(lines.iter().any(|l| l.contains(&selected)));
        press(&mut ui, &m, KeyCode::Char('g'));
        let lines = render(&mut ui, &m, size, &no_names);
        assert!(!lines.iter().any(|l| l.contains(&selected)));
        press(&mut ui, &m, KeyCode::Enter);
        assert!(ui.details && ui.aircraft.key.is_some());
    }
    #[test]
    fn tcas_has_its_own_panel_with_senders_first() {
        let mut model = fixture();
        for value in [
            json!({"timestamp":110.,"uf":"0","icao24":"3991ea","frame":"00000000000000"}),
            json!({"timestamp":111.,"uf":"0","icao24":"3991ea","frame":"00000000000000"}),
            json!({"timestamp":112.,"uf":"16","kind":"acas_b","ap":"ffffff","icao24":"394a0b","address_role":"sender","frame":"8080000032000000394a0ba4bc00"}),
        ] {
            model.ingest(Message::parse(value).unwrap());
        }
        let mut ui = Ui::default();
        let lines = render(&mut ui, &model, (120, 40), &no_names);
        let row = |a: &str| lines.iter().position(|l| l.contains(a)).unwrap();
        assert!(row("394a0b") < row("3991ea") && row("3991ea") > row("sent"));
        assert!(lines.iter().any(|l| l.contains("2 aircraft on tcas")));
        // Not enough height for three panels: TCAS replaces aircraft when focused.
        let shown = |ui: &mut Ui| {
            render(ui, &model, (80, 24), &no_names)
                .iter()
                .any(|l| l.contains("394a0b"))
        };
        assert!(!shown(&mut ui));
        press(&mut ui, &model, KeyCode::BackTab);
        assert!(shown(&mut ui));
        press(&mut ui, &model, KeyCode::Tab);
        assert_eq!(ui.focus, Panel::Radars);
    }
    fn heights(ui: &Ui) -> Vec<u16> {
        ui.areas.iter().map(|a| a.1.height).collect()
    }
    fn drag(ui: &mut Ui, model: &Model, size: (u16, u16), from: u16, to: u16) {
        use MouseEventKind::{Down, Drag, Up};
        for (kind, row) in [
            (Down(MouseButton::Left), from),
            (Drag(MouseButton::Left), to),
            (Up(MouseButton::Left), to),
        ] {
            let modifiers = KeyModifiers::NONE;
            ui.mouse(MouseEvent {
                kind,
                column: 10,
                row,
                modifiers,
            });
        }
        render(ui, model, size, &no_names);
    }
    #[test]
    fn automatic_heights_grow_within_their_share_and_never_shrink() {
        let size = (120, 51);
        let mut ui = Ui::default();
        let mut model = Model::new(Default::default());
        render(&mut ui, &model, size, &no_names);
        assert_eq!(heights(&ui), [4, 42, 4]);
        for i in 0..30 {
            ingest(
                &mut model,
                100.,
                &format!("39{i:04x}"),
                &format!("II{}", i % 3 + 1),
            );
            model.ingest(Message::parse(json!({"timestamp":100.,"uf":"0","icao24":format!("4b{i:04x}"),"frame":"00000000000000"})).unwrap());
        }
        render(&mut ui, &model, size, &no_names);
        // Three radars and II0, and 35 % of 50 lines.
        let radars = model.radars.len() as u16 + 3;
        assert_eq!(heights(&ui), [radars, 50 - radars - 17, 17]);
        model.advance(1000.);
        render(&mut ui, &model, size, &no_names);
        assert!(model.tcas.is_empty());
        assert_eq!(heights(&ui), [radars, 50 - radars - 17, 17]);
        for i in 1..16 {
            ingest(&mut model, 1001., "394a0b", &format!("II{i}"));
        }
        render(&mut ui, &model, size, &no_names);
        assert_eq!(heights(&ui), [10, 23, 17]);
        ui.reset();
        render(&mut ui, &Model::new(Default::default()), size, &no_names);
        assert_eq!(heights(&ui), [10, 23, 17]);
    }
    #[test]
    fn dragged_borders_fix_one_panel_and_leave_the_other_automatic() {
        let size = (120, 51);
        let mut ui = Ui::default();
        let mut model = fixture();
        render(&mut ui, &model, size, &no_names);
        let before = heights(&ui);
        // A click, or a drag from elsewhere, changes nothing.
        drag(&mut ui, &model, size, before[0], before[0]);
        drag(&mut ui, &model, size, 20, 30);
        assert_eq!(heights(&ui), before);
        assert!(ui.radars.height.fixed.is_none());
        // Either of the two adjacent border lines can be held.
        drag(&mut ui, &model, size, before[0] - 1, before[0] + 9);
        assert_eq!(heights(&ui)[0], before[0] + 10);
        drag(&mut ui, &model, size, before[0] + 10, 5);
        assert_eq!(heights(&ui)[0], 5);
        for i in 0..15 {
            ingest(&mut model, 120., "394a0b", &format!("II{i}"));
            model.ingest(Message::parse(json!({"timestamp":120.,"uf":"0","icao24":format!("4b{i:04x}"),"frame":"00000000000000"})).unwrap());
        }
        render(&mut ui, &model, size, &no_names);
        assert_eq!(heights(&ui), [5, 28, 17]);
        // Up to the top: the aircraft keep one row, the radars do not move.
        drag(&mut ui, &model, size, 33, 0);
        assert_eq!(heights(&ui), [5, 4, 41]);
        // A smaller terminal still shows every panel.
        render(&mut ui, &model, (120, 30), &no_names);
        assert_eq!(heights(&ui), [5, 4, 20]);
    }
    #[test]
    fn registers_have_fixed_columns_and_the_rare_ones_share_one() {
        let mut model = Model::new(Default::default());
        for i in 0..12 {
            for bds in ["40", "05"] {
                model.ingest(Message::parse(json!({"timestamp":100. + 5. * i as f64,"uf":"5","icao24":"394a0b","interrogator":"II3","bds":bds,"frame":"20970000b1c8a9"})).unwrap());
            }
        }
        ingest(&mut model, 156., "394a0b", "II3");
        let mut ui = Ui::default();
        let mut lines = |width| render(&mut ui, &model, (width, 40), &no_names);
        let cell = |lines: &[String], row: &str, header: &str| {
            let line = lines.iter().position(|l| l.contains(header)).unwrap();
            let chars = |l: &str| l.chars().collect::<Vec<_>>();
            let at = lines[line].chars().collect::<String>();
            let start = at[..at.find(header).unwrap()].chars().count();
            let row = lines[line..].iter().find(|l| l.contains(row)).unwrap();
            chars(row)[start..start + 5]
                .iter()
                .collect::<String>()
                .trim()
                .to_owned()
        };
        let wide = lines(160);
        assert_eq!(cell(&wide, "II3", "bds40"), "5.0s");
        assert_eq!(cell(&wide, "II3", "bds20"), "×1");
        assert_eq!(cell(&wide, "II3", "bds60"), "");
        assert!(wide
            .iter()
            .any(|l| l.contains("394a0b") && l.contains("05 5.0s")));
        assert_eq!(cell(&lines(100), "II3", "bds40"), "5.0s");
        assert!(!lines(100).iter().any(|l| l.contains("bds20")));
        assert!(!lines(80).iter().any(|l| l.contains("bds40")));
    }
    #[test]
    fn renders_at_every_size() {
        let m = fixture();
        let mut ui = Ui::default();
        for size in [
            (80, 24),
            (120, 30),
            (180, 40),
            (48, 5),
            (40, 12),
            (10, 4),
            (1, 1),
        ] {
            for (details, help) in [(false, false), (true, false), (false, true)] {
                (ui.details, ui.help) = (details, help);
                render(&mut ui, &m, size, &no_names);
            }
        }
    }
}
