use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn date(text: &str) -> Option<NaiveDate> {
    ["%Y-%m-%d", "%d.%m.%Y", "%d/%m/%Y"]
        .iter()
        .find_map(|pattern| NaiveDate::parse_from_str(text.trim(), pattern).ok())
}

pub fn time(text: &str) -> Option<NaiveTime> {
    ["%H:%M:%S", "%H:%M"]
        .iter()
        .find_map(|pattern| NaiveTime::parse_from_str(text.trim(), pattern).ok())
}

pub fn timestamp(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f")
        .ok()
        .or_else(|| {
            DateTime::parse_from_rfc3339(text)
                .ok()
                .map(|value| value.naive_local())
        })
}

pub fn stamp(value: NaiveDateTime) -> String {
    value.format("%Y-%m-%dT%H:%M:%S%.f").to_string()
}

pub fn clock(value: NaiveTime) -> String {
    value.format("%H:%M:%S").to_string()
}

pub fn duration(seconds: i64) -> String {
    let value = seconds.unsigned_abs();
    format!(
        "{:02}:{:02}:{:02}",
        value / 3600,
        value / 60 % 60,
        value % 60
    )
}

pub fn duration_seconds(value: &str) -> i64 {
    let parts: Vec<_> = value.trim().split(':').collect();
    match parts.as_slice() {
        [hours, minutes] => {
            hours.parse::<i64>().unwrap_or_default() * 3600
                + minutes.parse::<i64>().unwrap_or_default() * 60
        }
        [hours, minutes, seconds] => {
            hours.parse::<i64>().unwrap_or_default() * 3600
                + minutes.parse::<i64>().unwrap_or_default() * 60
                + seconds.parse::<i64>().unwrap_or_default()
        }
        _ => 0,
    }
}

pub fn decimal(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    let normalized = if trimmed.contains(',') {
        trimmed.replace('.', "").replace(',', ".")
    } else {
        trimmed.to_owned()
    };
    normalized
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

pub fn comma(value: f64) -> String {
    format!("{value:.2}").replace('.', ",")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Preferences {
    pub interval_seconds: u64,
    pub idle_threshold_seconds: u64,
    pub start_offset_minutes: i64,
    pub target_net_hours: f64,
    pub week_target_hours: f64,
    pub always_on_top: bool,
    pub notify_target_reached: bool,
    pub theme: String,
    pub pause_windows: Vec<PauseWindow>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            interval_seconds: 5,
            idle_threshold_seconds: 20,
            start_offset_minutes: 0,
            target_net_hours: 8.0,
            week_target_hours: 40.0,
            always_on_top: false,
            notify_target_reached: true,
            theme: "Dark".into(),
            pause_windows: vec![
                PauseWindow::new("Morning", "Frühstück", "08:55", "09:35"),
                PauseWindow::new("Noon", "Mittag", "11:55", "12:45"),
            ],
            extra: BTreeMap::new(),
        }
    }
}

impl Preferences {
    pub fn normalize(&mut self) {
        self.interval_seconds = self.interval_seconds.clamp(1, 60);
        self.idle_threshold_seconds = self.idle_threshold_seconds.clamp(1, 600);
        self.start_offset_minutes = self.start_offset_minutes.clamp(0, 240);
        self.target_net_hours = self.target_net_hours.clamp(0.5, 24.0);
        self.week_target_hours = self.week_target_hours.clamp(1.0, 100.0);
    }

    pub fn target(&self) -> i64 {
        (self.target_net_hours * 3600.0).round() as i64
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PauseWindow {
    pub key: String,
    pub label: String,
    pub start: String,
    pub end: String,
    pub enabled: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl PauseWindow {
    pub fn new(key: &str, label: &str, start: &str, end: &str) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            start: start.into(),
            end: end.into(),
            enabled: true,
            extra: BTreeMap::new(),
        }
    }
}

pub fn pause_column(key: &str) -> String {
    match key {
        "Morning" => "Pause_08_55_09_35".into(),
        "Noon" => "Pause_11_55_12_45".into(),
        "Manual" => "Pause_Manuell".into(),
        key => format!("Pause_{key}"),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Pause {
    pub kind: String,
    pub key: String,
    pub label: String,
    pub start: String,
    pub end: String,
}

impl Pause {
    pub fn new(key: &str, label: &str, from: NaiveDateTime, to: NaiveDateTime) -> Self {
        Self {
            kind: if key == "Manual" { "Manual" } else { "Auto" }.into(),
            key: key.into(),
            label: label.into(),
            start: stamp(from),
            end: stamp(to),
        }
    }

    pub fn bounds(&self) -> Option<(NaiveDateTime, NaiveDateTime)> {
        Some((timestamp(&self.start)?, timestamp(&self.end)?))
    }
}

pub fn parse_pause_text(day: NaiveDate, text: &str) -> (Vec<Pause>, bool) {
    let mut pauses = Vec::new();
    let mut rounded = 0;
    for part in text.split(';') {
        let part = part.trim();
        let (range, label) = part.split_once(" (").unwrap_or((part, "Pause"));
        let Some((start, end)) = range.split_once('-') else {
            continue;
        };
        let (Some(start), Some(end)) = (time(start), time(end)) else {
            continue;
        };
        if start < end {
            let label = label.trim_end_matches(')');
            pauses.push(Pause::new(
                label,
                label,
                day.and_time(start),
                day.and_time(end),
            ));
        } else if start == end {
            rounded += 1;
        }
    }
    (pauses, rounded > 1)
}

pub fn merge_pause_ranges(pauses: &[Pause]) -> Vec<Pause> {
    let mut ordered: Vec<_> = pauses
        .iter()
        .filter_map(|pause| {
            let (start, end) = pause.bounds()?;
            (start < end).then_some((pause, start, end))
        })
        .collect();
    ordered.sort_by_key(|(pause, start, _)| (&pause.key, &pause.label, *start));
    let mut merged: Vec<Pause> = Vec::new();
    for (pause, start, end) in ordered {
        if let Some(last) = merged.last_mut()
            && last.key == pause.key
            && last.label == pause.label
            && let Some((_, last_end)) = last.bounds()
            && start <= last_end
        {
            if end > last_end {
                last.end = stamp(end);
            }
        } else {
            merged.push(pause.clone());
        }
    }
    merged.sort_by_key(|pause| pause.bounds().unwrap().0);
    merged
}

pub fn pauses_overlap(pauses: &[Pause]) -> bool {
    let mut intervals: Vec<_> = pauses.iter().filter_map(Pause::bounds).collect();
    intervals.sort_unstable();
    intervals.windows(2).any(|pair| pair[0].1 > pair[1].0)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Session {
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    pub start_pending: bool,
    pub start_candidate_at: String,
    pub gross_seconds: f64,
    pub manual_pause_seconds: f64,
    pub manual_pause_active: bool,
    pub manual_pause_started_at: String,
    pub manual_pause_counted_until: String,
    pub pause_intervals: Vec<Pause>,
    pub note: String,
    pub last_control_id: String,
    pub last_timestamp: String,
    pub pending_days: Vec<Session>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Session {
    pub fn new(now: NaiveDateTime) -> Self {
        Self {
            date: now.date().to_string(),
            start_pending: true,
            last_timestamp: stamp(now),
            ..Self::default()
        }
    }

    pub fn add_pause(&mut self, key: &str, label: &str, from: NaiveDateTime, to: NaiveDateTime) {
        if from >= to {
            return;
        }
        let mut covered: Vec<_> = self
            .pause_intervals
            .iter()
            .filter_map(Pause::bounds)
            .filter(|(start, end)| *start < to && *end > from)
            .collect();
        covered.sort_unstable();
        let mut cursor = from;
        for (start, end) in covered {
            if cursor < start {
                self.record_pause(key, label, cursor, start);
            }
            cursor = cursor.max(end);
            if cursor >= to {
                return;
            }
        }
        self.record_pause(key, label, cursor, to);
    }

    fn record_pause(&mut self, key: &str, label: &str, from: NaiveDateTime, to: NaiveDateTime) {
        let seconds = (to - from).num_milliseconds() as f64 / 1000.0;
        if key == "Manual" {
            self.manual_pause_seconds += seconds;
            self.manual_pause_counted_until = stamp(to);
        } else {
            let property = format!("Pause{key}Seconds");
            let total = self
                .extra
                .get(&property)
                .and_then(Value::as_f64)
                .unwrap_or_default();
            self.extra.insert(property, Value::from(total + seconds));
            self.extra
                .insert(format!("Pause{key}CountedUntil"), Value::from(stamp(to)));
        }
        if let Some(last) = self
            .pause_intervals
            .iter_mut()
            .rev()
            .find(|pause| pause.key == key)
            && let Some((_, end)) = last.bounds()
            && end == from
        {
            last.end = stamp(to);
            return;
        }
        self.pause_intervals.push(Pause::new(key, label, from, to));
    }

    pub fn pause_by_key(&self) -> BTreeMap<String, i64> {
        let mut totals: BTreeMap<String, f64> = BTreeMap::new();
        for pause in &self.pause_intervals {
            if pause.kind != "Imported"
                && let Some((from, to)) = pause.bounds()
            {
                *totals.entry(pause.key.clone()).or_default() +=
                    (to - from).num_milliseconds().max(0) as f64 / 1000.0;
            }
        }
        for (property, value) in &self.extra {
            if let Some(key) = property
                .strip_prefix("Pause")
                .and_then(|name| name.strip_suffix("Seconds"))
            {
                let total = totals.entry(key.into()).or_default();
                *total = total.max(value.as_f64().unwrap_or_default());
            }
        }
        let manual = totals.entry("Manual".into()).or_default();
        *manual = manual.max(self.manual_pause_seconds);
        totals
            .into_iter()
            .map(|(key, seconds)| (key, seconds.round() as i64))
            .collect()
    }

    pub fn pause_total(&self) -> i64 {
        self.pause_by_key().values().sum()
    }

    pub fn net(&self) -> i64 {
        (self.gross_seconds.round() as i64 - self.pause_total()).max(0)
    }

    pub fn pause_text(&self) -> String {
        let mut intervals: Vec<_> = self
            .pause_intervals
            .iter()
            .filter_map(|pause| pause.bounds().map(|bounds| (pause, bounds)))
            .collect();
        intervals.sort_by_key(|(_, (from, _))| *from);
        intervals
            .iter()
            .map(|(pause, (from, to))| {
                let end = if to.date() > from.date() {
                    "23:59:59".into()
                } else {
                    clock(to.time())
                };
                format!("{}-{end} ({})", clock(from.time()), pause.label)
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn toggle_manual_pause(&mut self, now: NaiveDateTime) {
        self.manual_pause_active = !self.manual_pause_active;
        self.manual_pause_started_at = if self.manual_pause_active {
            stamp(now)
        } else {
            String::new()
        };
        self.manual_pause_counted_until = self.manual_pause_started_at.clone();
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Entry {
    pub id: String,
    pub datum: String,
    pub erfasst_am: String,
    pub stunden: f64,
    pub projekt: String,
    pub beschreibung: String,
}

pub fn daily_activity_balance(entries: &[Entry], day: NaiveDate, net_seconds: i64) -> (i64, i64) {
    let booked_hours: f64 = entries
        .iter()
        .filter(|entry| date(&entry.datum) == Some(day))
        .map(|entry| entry.stunden)
        .sum();
    let booked_seconds = (booked_hours * 3600.0).round() as i64;
    (
        booked_seconds,
        net_seconds.saturating_sub(booked_seconds).max(0),
    )
}

fn measure(
    state: &mut Session,
    from: NaiveDateTime,
    to: NaiveDateTime,
    idle_at: NaiveDateTime,
    count_prior_idle: bool,
    settings: &Preferences,
) {
    if to <= from {
        return;
    }
    state.gross_seconds += (to - from).num_milliseconds() as f64 / 1000.0;
    let day = from.date();
    state.end_time = if to.date() == day {
        clock(to.time())
    } else {
        "23:59:59".into()
    };
    if state.manual_pause_active {
        let started = timestamp(&state.manual_pause_started_at).unwrap_or(from);
        state.add_pause("Manual", "Manuell", from.max(started), to);
    } else if (to - idle_at).num_milliseconds() >= settings.idle_threshold_seconds as i64 * 1000 {
        for window in settings
            .pause_windows
            .iter()
            .filter(|window| window.enabled)
        {
            if let (Some(start), Some(end)) = (time(&window.start), time(&window.end)) {
                let already_counted = state
                    .extra
                    .get(&format!("Pause{}CountedUntil", window.key))
                    .and_then(Value::as_str)
                    .and_then(timestamp);
                let session_start = time(&state.start_time)
                    .map(|start| day.and_time(start))
                    .unwrap_or(from);
                let mut start = day.and_time(start).max(idle_at).max(session_start);
                if !count_prior_idle {
                    start = start.max(from);
                }
                let start = start.max(already_counted.unwrap_or(start));
                state.add_pause(&window.key, &window.label, start, to.min(day.and_time(end)));
            }
        }
    }
}

pub fn advance(state: &mut Session, now: NaiveDateTime, idle: Duration, settings: &Preferences) {
    let last = timestamp(&state.last_timestamp).unwrap_or(now);
    let interval = Duration::seconds(settings.interval_seconds as i64);
    let continuous = now >= last && now - last <= interval * 4;
    let remaining = if continuous { last } else { now - interval };
    let idle_at = now - idle;
    let active = idle.num_milliseconds() < settings.idle_threshold_seconds as i64 * 1000;
    let midnight = now.date().and_time(NaiveTime::MIN);

    if date(&state.date) != Some(now.date()) {
        let mut next = Session::new(now);
        let crossed_midnight =
            continuous && last < midnight && last.date().succ_opt() == Some(now.date());
        let mut day_end_start = last;
        if crossed_midnight
            && state.start_pending
            && let Some(candidate) = timestamp(&state.start_candidate_at)
            && candidate.date() == last.date()
            && candidate < midnight
            && (active || now - candidate >= start_confirmation(settings))
        {
            day_end_start = (candidate - Duration::minutes(settings.start_offset_minutes))
                .max(last.date().and_time(NaiveTime::MIN));
            state.start_time = clock(day_end_start.time());
            state.start_pending = false;
            state.start_candidate_at.clear();
        }
        next.pending_days = std::mem::take(&mut state.pending_days);
        if crossed_midnight && !state.start_pending {
            measure(state, day_end_start, midnight, idle_at, true, settings);
            if active || state.manual_pause_active {
                next.start_pending = false;
                next.start_time = "00:00:00".into();
                next.manual_pause_active = state.manual_pause_active;
                if next.manual_pause_active {
                    next.manual_pause_started_at = stamp(midnight);
                }
                measure(&mut next, midnight, now, idle_at, true, settings);
            }
        }
        if state.manual_pause_active && !next.manual_pause_active {
            next.manual_pause_active = true;
            next.manual_pause_started_at = stamp(now);
        }
        if !state.start_pending && !state.start_time.is_empty() {
            next.pending_days.push(std::mem::take(state));
        }
        *state = next;
        return;
    }

    if state.start_pending {
        if let Some(candidate) = timestamp(&state.start_candidate_at) {
            if now - candidate >= start_confirmation(settings) {
                let start =
                    (candidate - Duration::minutes(settings.start_offset_minutes)).max(midnight);
                state.start_time = clock(start.time());
                state.start_pending = false;
                state.start_candidate_at.clear();
                measure(state, start, now, idle_at, true, settings);
            }
        } else if active {
            state.start_candidate_at = stamp(idle_at.max(midnight));
        }
    } else if now >= last {
        measure(
            state,
            remaining.max(midnight),
            now,
            idle_at,
            continuous,
            settings,
        );
    }
    state.last_timestamp = stamp(now);
}

fn start_confirmation(settings: &Preferences) -> Duration {
    let seconds = (settings.interval_seconds * 2)
        .max(5)
        .min(settings.idle_threshold_seconds);
    Duration::seconds(seconds as i64)
}
