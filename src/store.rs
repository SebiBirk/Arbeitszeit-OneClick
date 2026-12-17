use crate::todos::Todos;
use crate::{
    model::{
        Entry, Pause, Preferences, Session, clock, comma, date, decimal, duration,
        duration_seconds, pause_column, time,
    },
    paths,
};
use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub type Row = BTreeMap<String, String>;

const DAYS: &str = "Arbeitszeiten.csv";
const ACTIVITIES: &str = "Arbeitszeit_Taetigkeiten.csv";
const ENTRIES: &str = "taetigkeiten.json";
const SETTINGS: &str = "settings.json";
const STATE: &str = "state.json";
const TODOS: &str = "todos.json";
const CSV_TEXT_MARKER: &str = "_Arbeitszeit_CsvTextV1:";
const ENTRY_COLUMNS: [&str; 6] = [
    "Id",
    "Datum",
    "ErfasstAm",
    "Stunden",
    "Projekt",
    "Beschreibung",
];
const DAY_COLUMNS: [&str; 16] = [
    "Datum",
    "Start",
    "Ende",
    "Brutto",
    "Pause_08_55_09_35",
    "Pause_11_55_12_45",
    "Pause_Manuell",
    "Pause_Gesamt",
    "Netto",
    "Netto_Stunden_Dezimal",
    "Taetigkeiten_Stunden",
    "Taetigkeiten_Anzahl",
    "Taetigkeiten_Details",
    "Status",
    "Notiz",
    "Pausen_Zeitraeume",
];

pub fn field<'a>(row: &'a Row, name: &str) -> &'a str {
    row.get(name).map(String::as_str).unwrap_or_default()
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match paths::read(path) {
        Ok(bytes) => decode_json(path, &bytes).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn decode_json<T: DeserializeOwned>(path: &Path, bytes: &[u8]) -> Result<T> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    serde_json::from_slice(bytes)
        .map_err(|error| io::Error::other(format!("{} — {error}", path.display())).into())
}

pub fn managed_data_dir() -> Result<PathBuf> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct PreviousInstallation {
        data_dir: PathBuf,
    }

    let local = crate::platform::local_app_data()?;
    let previous = local.join("Programs").join("Arbeitszeit");
    if previous.is_dir()
        && let Some(previous) =
            read_json::<PreviousInstallation>(&previous.join("installation.json"))?
    {
        // This is a per-user configuration. Windows Installer never reads it.
        return Ok(paths::directory(&previous.data_dir, false)?);
    }
    let default = local.join("Arbeitszeit");
    let portable = local.join("Arbeitszeit-Rust");
    if ![DAYS, ACTIVITIES, ENTRIES, SETTINGS, STATE, TODOS]
        .iter()
        .any(|name| default.join(name).exists())
        && [DAYS, ACTIVITIES, ENTRIES, SETTINGS, STATE, TODOS]
            .iter()
            .any(|name| portable.join(name).exists())
    {
        return Ok(portable);
    }
    Ok(default)
}

pub fn atomic_write(path: &Path, write: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let _parents = paths::file_path(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Zielordner fehlt"))?;
    let mut temporary = NamedTempFile::new_in(parent)?;
    write(temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    paths::file_path(path)?;
    temporary.persist(path).map_err(|error| {
        io::Error::new(
            error.error.kind(),
            format!("{} — {}", path.display(), error.error),
        )
    })?;
    Ok(())
}

pub fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<()> {
    match paths::read(path) {
        Ok(previous) if previous == bytes => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    atomic_write(path, |file| Ok(file.write_all(bytes)?))
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    // Windows PowerShell 5.1 needs the BOM to decode non-ASCII text as UTF-8.
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    serde_json::to_writer_pretty(&mut bytes, value)?;
    write_if_changed(path, &bytes)
}

#[derive(Default)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Row>,
}

fn spreadsheet_text(value: &str) -> bool {
    let first = value.chars().next();
    let content = value.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if matches!(first, Some('\t' | '\r' | '\n')) {
        return true;
    }
    match content.chars().next() {
        Some('-') if content == value => !content
            .replace(',', ".")
            .parse::<f64>()
            .is_ok_and(f64::is_finite),
        Some('=' | '+' | '-' | '@' | '＝' | '＋' | '－' | '＠') => true,
        _ => false,
    }
}

fn encode_csv(values: impl IntoIterator<Item = String>) -> (Vec<String>, String) {
    let mut escaped = Vec::new();
    let values = values
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            if spreadsheet_text(&value) {
                escaped.push(index.to_string());
                format!("'{value}")
            } else {
                value
            }
        })
        .collect();
    (values, escaped.join(","))
}

fn decode_csv(values: &mut [String], escaped: &str) -> Result<()> {
    for index in escaped.split(',').filter(|index| !index.is_empty()) {
        let value = values
            .get_mut(index.parse::<usize>()?)
            .ok_or("Ungültige CSV-Textmarkierung.")?;
        if !value.starts_with('\'') {
            return Err("Ungültige CSV-Textmarkierung.".into());
        }
        value.remove(0);
    }
    Ok(())
}

impl Table {
    pub fn read(path: &Path) -> Result<Self> {
        let file = match paths::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.into()),
        };
        Self::decode(path, file)
    }

    fn decode(path: &Path, reader: impl io::Read) -> Result<Self> {
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(b';')
            .flexible(true)
            .from_reader(reader);
        let mut headers: Vec<String> = reader.headers()?.iter().map(str::to_owned).collect();
        let encoded = headers
            .last()
            .is_some_and(|last| last.starts_with(CSV_TEXT_MARKER));
        if encoded {
            let marker = headers.pop().expect("marker header exists");
            decode_csv(&mut headers, &marker[CSV_TEXT_MARKER.len()..])?;
        }
        let mut rows = Vec::new();
        for result in reader.records() {
            let row = result?;
            let mut cells: Vec<String> = row.iter().map(str::to_owned).collect();
            if encoded && cells.len() == headers.len() + 1 {
                let marker = cells.pop().expect("marker cell exists");
                decode_csv(&mut cells, &marker)?;
            } else if encoded || cells.len() > headers.len() {
                return Err(io::Error::other(format!(
                    "{} enthält eine Zeile ohne passende Spalten.",
                    path.display()
                ))
                .into());
            }
            rows.push(headers.iter().cloned().zip(cells).collect());
        }
        Ok(Self { headers, rows })
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let (mut headers, escaped_headers) = encode_csv(self.headers.iter().cloned());
        let rows: Vec<_> = self
            .rows
            .iter()
            .map(|row| encode_csv(self.headers.iter().map(|name| field(row, name).to_owned())))
            .collect();
        let encoded =
            !escaped_headers.is_empty() || rows.iter().any(|(_, escaped)| !escaped.is_empty());
        if encoded {
            headers.push(format!("{CSV_TEXT_MARKER}{escaped_headers}"));
        }
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        {
            let mut writer = csv::WriterBuilder::new()
                .delimiter(b';')
                .quote_style(csv::QuoteStyle::Always)
                .terminator(csv::Terminator::CRLF)
                .from_writer(&mut bytes);
            writer.write_record(headers)?;
            for (mut cells, escaped) in rows {
                if encoded {
                    cells.push(escaped);
                }
                writer.write_record(cells)?;
            }
            writer.flush()?;
        }
        write_if_changed(path, &bytes)
    }

    pub fn add_column(&mut self, name: &str) {
        if !self.headers.iter().any(|header| header == name) {
            self.headers.push(name.into());
        }
    }
}

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Result<Self> {
        let dir = paths::directory(&dir, true)?;
        Ok(Self {
            dir: dir.canonicalize()?,
        })
    }

    pub fn bootstrap(&self, source: &Path) -> Result<usize> {
        let source = paths::directory(source, false)?;
        if [DAYS, ACTIVITIES, ENTRIES, SETTINGS, STATE, TODOS]
            .iter()
            .any(|name| self.dir.join(name).exists())
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Der Zielordner enthält bereits Arbeitszeitdaten.",
            )
            .into());
        }
        let mut staged = Vec::new();
        let _parents = paths::file_path(&self.dir.join(STATE))?;
        for name in [DAYS, ACTIVITIES, ENTRIES, SETTINGS, STATE, TODOS] {
            let path = source.join(name);
            let bytes = match paths::read(&path) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            // Validate precisely the bytes that will be installed.
            match name {
                DAYS | ACTIVITIES => {
                    Table::decode(&path, bytes.as_slice())?;
                }
                SETTINGS => {
                    decode_json::<Preferences>(&path, &bytes)?;
                }
                STATE => {
                    decode_json::<Session>(&path, &bytes)?;
                }
                TODOS => {
                    decode_json::<Todos>(&path, &bytes)?;
                }
                ENTRIES => {
                    decode_json::<Vec<Entry>>(&path, &bytes).or_else(|_| {
                        decode_json::<Entry>(&path, &bytes).map(|entry| vec![entry])
                    })?;
                }
                _ => unreachable!("known import filename"),
            }
            let mut temporary = NamedTempFile::new_in(&self.dir)?;
            temporary.write_all(&bytes)?;
            temporary.as_file().sync_all()?;
            staged.push((self.dir.join(name), temporary));
        }
        let mut committed = Vec::with_capacity(staged.len());
        for (path, temporary) in staged {
            if let Err(error) = temporary.persist_noclobber(&path) {
                for created in committed {
                    if let Err(rollback) = fs::remove_file(created) {
                        return Err(io::Error::other(format!(
                            "Import fehlgeschlagen: {error}. Rücknahme fehlgeschlagen: {rollback}"
                        ))
                        .into());
                    }
                }
                return Err(error.into());
            }
            committed.push(path);
        }
        Ok(committed.len())
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    pub fn todos(&self) -> Result<Todos> {
        Ok(read_json(&self.dir.join(TODOS))?.unwrap_or_default())
    }

    pub fn save_todos(&self, todos: &Todos) -> Result<()> {
        write_json(&self.dir.join(TODOS), todos)
    }

    pub fn preferences(&self) -> Result<Preferences> {
        let mut settings: Preferences = read_json(&self.dir.join(SETTINGS))?.unwrap_or_default();
        settings.normalize();
        Ok(settings)
    }

    pub fn save_preferences(&self, settings: &Preferences) -> Result<()> {
        write_json(&self.dir.join(SETTINGS), settings)
    }

    pub fn session(&self, now: NaiveDateTime, settings: &Preferences) -> Result<Session> {
        if let Some(state) = read_json::<Session>(&self.dir.join(STATE))? {
            return Ok(state);
        }
        let days = self.days()?;
        Ok(days
            .rows
            .iter()
            .rev()
            .find(|row| date(field(row, "Datum")) == Some(now.date()))
            .map(|row| session_from_row(row, now, settings))
            .unwrap_or_else(|| Session::new(now)))
    }

    pub fn save_session(&self, state: &Session) -> Result<()> {
        write_json(&self.dir.join(STATE), state)
    }

    pub fn days(&self) -> Result<Table> {
        Table::read(&self.dir.join(DAYS))
    }

    pub fn protect_existing_csv(&self) -> Result<()> {
        for name in [DAYS, ACTIVITIES] {
            let path = self.dir.join(name);
            let table = Table::read(&path)?;
            if table.headers.iter().any(|header| spreadsheet_text(header))
                || table
                    .rows
                    .iter()
                    .any(|row| row.values().any(|value| spreadsheet_text(value)))
            {
                table.write(&path)?;
            }
        }
        Ok(())
    }

    pub fn entries(&self) -> Result<Vec<Entry>> {
        let path = self.dir.join(ENTRIES);
        if let Some(json) = read_json::<serde_json::Value>(&path)? {
            return if json.is_array() {
                Ok(serde_json::from_value(json)?)
            } else {
                Ok(vec![serde_json::from_value(json)?])
            };
        }
        let table = Table::read(&self.dir.join(ACTIVITIES))?;
        table
            .rows
            .iter()
            .filter(|row| !field(row, "Datum").is_empty())
            .map(|row| {
                let date_text = field(row, "Datum");
                let hours = decimal(field(row, "Stunden")).ok_or_else(|| {
                    io::Error::other(format!("Ungültige Tätigkeitsstunden am {date_text}."))
                })?;
                Ok(Entry {
                    id: field(row, "Id").into(),
                    datum: date(date_text)
                        .map(|day| day.to_string())
                        .unwrap_or_else(|| date_text.into()),
                    erfasst_am: field(row, "ErfasstAm").into(),
                    stunden: hours,
                    projekt: field(row, "Projekt").into(),
                    beschreibung: field(row, "Beschreibung").into(),
                })
            })
            .collect()
    }

    pub fn save_entries(&self, entries: &[Entry]) -> Result<()> {
        write_json(&self.dir.join(ENTRIES), &entries)
    }

    pub fn export_entries_if_needed(&self) -> Result<()> {
        let json = self.dir.join(ENTRIES);
        let csv = self.dir.join(ACTIVITIES);
        let updated = match paths::open(&json) {
            Ok(file) => file.metadata()?.modified()?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        paths::file_path(&csv)?;
        if paths::open(&csv)
            .and_then(|file| file.metadata())
            .and_then(|item| item.modified())
            .is_ok_and(|written| written >= updated)
        {
            return Ok(());
        }
        let entries = self.entries()?;
        let mut ordered: Vec<_> = entries.iter().collect();
        ordered.sort_by_key(|entry| (&entry.datum, &entry.erfasst_am));
        Table {
            headers: ENTRY_COLUMNS.into_iter().map(str::to_owned).collect(),
            rows: ordered
                .iter()
                .map(|entry| {
                    ENTRY_COLUMNS
                        .into_iter()
                        .map(str::to_owned)
                        .zip([
                            entry.id.clone(),
                            entry.datum.clone(),
                            entry.erfasst_am.clone(),
                            comma(entry.stunden),
                            entry.projekt.clone(),
                            entry.beschreibung.clone(),
                        ])
                        .collect()
                })
                .collect(),
        }
        .write(&csv)
    }

    pub fn write_days(
        &self,
        states: &[&Session],
        settings: &Preferences,
        entries: &[Entry],
    ) -> Result<()> {
        let mut table = self.days()?;
        for name in DAY_COLUMNS {
            table.add_column(name);
        }
        for window in &settings.pause_windows {
            table.add_column(&pause_column(&window.key));
        }
        for state in states {
            let day = date(&state.date)
                .ok_or("Das Datum eines zu speichernden Arbeitstags ist ungültig.")?;
            let mut row = table
                .rows
                .iter()
                .rev()
                .find(|row| date(field(row, "Datum")) == Some(day))
                .cloned()
                .unwrap_or_default();
            table
                .rows
                .retain(|row| date(field(row, "Datum")) != Some(day));
            let net = state.net();
            row.extend([
                ("Datum".into(), state.date.clone()),
                ("Start".into(), state.start_time.clone()),
                ("Ende".into(), state.end_time.clone()),
                (
                    "Brutto".into(),
                    duration(state.gross_seconds.round() as i64),
                ),
                ("Pause_Gesamt".into(), duration(state.pause_total())),
                ("Netto".into(), duration(net)),
                ("Netto_Stunden_Dezimal".into(), comma(net as f64 / 3600.0)),
                (
                    "Status".into(),
                    if state.start_pending {
                        "Wartet auf Aktivität"
                    } else if state.manual_pause_active {
                        "Manuelle Pause"
                    } else {
                        "Arbeit"
                    }
                    .into(),
                ),
                ("Notiz".into(), state.note.clone()),
                ("Pausen_Zeitraeume".into(), state.pause_text()),
            ]);
            let pauses = state.pause_by_key();
            for key in ["Morning", "Noon", "Manual"]
                .into_iter()
                .chain(
                    settings
                        .pause_windows
                        .iter()
                        .map(|window| window.key.as_str()),
                )
                .chain(pauses.keys().map(String::as_str))
                .filter(|key| *key != "Imported")
            {
                let column = pause_column(key);
                table.add_column(&column);
                row.insert(column, duration(*pauses.get(key).unwrap_or(&0)));
            }
            table.rows.push(row);
        }
        if self.dir.join(ENTRIES).exists() || self.dir.join(ACTIVITIES).exists() {
            let mut by_day: BTreeMap<_, Vec<_>> = BTreeMap::new();
            for entry in entries {
                by_day.entry(date(&entry.datum)).or_default().push(entry);
            }
            for row in &mut table.rows {
                let Some(day) = date(field(row, "Datum")) else {
                    continue;
                };
                let items = by_day
                    .get(&Some(day))
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let hours = items.iter().map(|entry| entry.stunden).sum();
                let descriptions = items
                    .iter()
                    .map(|entry| {
                        let prefix = if entry.projekt.is_empty() {
                            String::new()
                        } else {
                            format!("{}: ", entry.projekt)
                        };
                        format!("{prefix}{} ({}h)", entry.beschreibung, comma(entry.stunden))
                    })
                    .collect::<Vec<_>>()
                    .join(" | ");
                row.insert("Taetigkeiten_Stunden".into(), comma(hours));
                row.insert("Taetigkeiten_Anzahl".into(), items.len().to_string());
                row.insert("Taetigkeiten_Details".into(), descriptions);
            }
        }
        table
            .rows
            .sort_by_key(|row| date(field(row, "Datum")).unwrap_or(NaiveDate::MAX));
        table.write(&self.dir.join(DAYS))
    }
}

pub fn session_from_row(row: &Row, now: NaiveDateTime, settings: &Preferences) -> Session {
    let day = date(field(row, "Datum")).unwrap_or(now.date());
    let mut state = Session::new(now);
    state.date = day.to_string();
    state.start_time = time(field(row, "Start")).map(clock).unwrap_or_default();
    state.end_time = time(field(row, "Ende")).map(clock).unwrap_or_default();
    state.start_pending = state.start_time.is_empty();
    state.note = field(row, "Notiz").into();
    state.gross_seconds = duration_seconds(field(row, "Brutto")) as f64;
    state.manual_pause_seconds = duration_seconds(field(row, "Pause_Manuell")) as f64;
    for window in &settings.pause_windows {
        let total = duration_seconds(field(row, &pause_column(&window.key)));
        state
            .extra
            .insert(format!("Pause{}Seconds", window.key), total.into());
    }
    let parts = field(row, "Pausen_Zeitraeume").split(';');
    for part in parts {
        let Some((times, label)) = part.trim().split_once(" (") else {
            continue;
        };
        let Some((start, end)) = times.split_once('-') else {
            continue;
        };
        let (Some(start), Some(end)) = (time(start), time(end)) else {
            continue;
        };
        let label = label.trim_end_matches(')');
        let key = settings
            .pause_windows
            .iter()
            .find(|window| window.label.eq_ignore_ascii_case(label))
            .map(|window| window.key.as_str())
            .unwrap_or("Manual");
        if start < end {
            state.pause_intervals.push(Pause::new(
                key,
                label,
                day.and_time(start),
                day.and_time(end),
            ));
        }
    }
    let remainder = duration_seconds(field(row, "Pause_Gesamt")) - state.pause_total();
    if remainder > 0 {
        state
            .extra
            .insert("PauseImportedSeconds".into(), remainder.into());
    }
    state
}
