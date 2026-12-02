#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod model;
mod platform;
mod report;
mod store;
mod todos;
mod ui;

#[cfg(test)]
mod tests;

use chrono::Local;
use model::{advance, date, stamp};
use std::{
    fs, io,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use store::{Result, Store, field, session_from_row};

const DAY_EXPORT_INTERVAL: Duration = Duration::from_secs(60);

struct TrackingUpdate {
    interval_seconds: u64,
    activity_export: Result<()>,
}

fn track_once(store: &Store, resuming: bool, export_today: bool) -> Result<TrackingUpdate> {
    let _guard = platform::data_lock()?;
    let settings = store.preferences()?;
    let now = Local::now().naive_local();
    let mut state = store.session(now, &settings)?;
    let changed_day = date(&state.date) != Some(now.date());
    let recover_today = resuming && changed_day;
    let waiting_for_start = state.start_pending;
    if resuming {
        state.last_timestamp = stamp(now);
    }
    let before = state.net();
    advance(&mut state, now, platform::idle(), &settings);
    if recover_today
        && let Ok(days) = store.days()
        && let Some(row) = days
            .rows
            .iter()
            .rev()
            .find(|row| date(field(row, "Datum")) == Some(now.date()))
    {
        let mut recovered = session_from_row(row, now, &settings);
        recovered.pending_days = std::mem::take(&mut state.pending_days);
        state = recovered;
    }
    let after = state.net();
    if settings.notify_target_reached
        && before < settings.target()
        && after >= settings.target()
        && state
            .extra
            .get("RustTargetReached")
            .and_then(serde_json::Value::as_bool)
            != Some(true)
    {
        state.extra.insert("RustTargetReached".into(), true.into());
    }
    store.save_session(&state)?;

    let entries = store.entries()?;
    let activity_export = store.export_entries_if_needed(&entries);
    let mut due: Vec<_> = state.pending_days.iter().collect();
    let started_work = !state.start_pending && (waiting_for_start || changed_day);
    if (export_today || started_work) && (!state.start_pending || !state.note.is_empty()) {
        due.push(&state);
    }
    if !due.is_empty() {
        store.write_days(&due, &settings, &entries)?;
        if !state.pending_days.is_empty() {
            state.pending_days.clear();
            store.save_session(&state)?;
        }
    }
    Ok(TrackingUpdate {
        interval_seconds: settings.interval_seconds,
        activity_export,
    })
}

fn track(store: &Store, once: bool, shares_legacy_directory: bool) -> Result<()> {
    let Some(_tracker) = platform::Mutex::acquire(store.path(), "Tracker", 0)? else {
        return Ok(());
    };
    let error_file = store.path().join("rust-tracker-error.txt");
    let _legacy_guard = if shares_legacy_directory {
        match platform::legacy_tracker_lock() {
            Ok(guard) => Some(guard),
            Err(error) => {
                let _ = fs::write(&error_file, error.to_string());
                return Err(error);
            }
        }
    } else {
        None
    };
    let stop_file = store.path().join("rust-tracker.stop");
    let mut last_error = String::new();
    let mut resuming = true;
    let mut next_day_export = Instant::now();
    let mut reminders = platform::ReminderNotifier::default();
    loop {
        if !once && stop_file.exists() {
            fs::remove_file(&stop_file)?;
            return track_once(store, resuming, true)?.activity_export;
        }
        let export_today = once || Instant::now() >= next_day_export;
        let result = track_once(store, resuming, export_today);
        if once {
            return result?.activity_export;
        }
        resuming = false;
        reminders.poll(store);
        let (interval, error) = match result {
            Ok(update) => {
                if export_today {
                    next_day_export = Instant::now() + DAY_EXPORT_INTERVAL;
                }
                (update.interval_seconds, update.activity_export.err())
            }
            Err(error) => (
                store
                    .preferences()
                    .map(|settings| settings.interval_seconds)
                    .unwrap_or(5),
                Some(error),
            ),
        };
        if let Some(error) = error {
            let message = error.to_string();
            if last_error != message {
                let _ = fs::write(&error_file, &message);
                last_error = message;
            }
        } else {
            if error_file.exists() {
                let _ = fs::remove_file(&error_file);
            }
            last_error.clear();
        }
        thread::sleep(Duration::from_secs(interval));
    }
}

fn run() -> Result<()> {
    let mut directory = None;
    let mut import = None;
    let mut tracker = false;
    let mut once = false;
    let mut check = false;
    let mut installed = false;
    let mut minimized = false;
    let mut take_snapshot = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--data-dir") => {
                directory = Some(PathBuf::from(
                    args.next().ok_or("--data-dir benötigt einen Ordner.")?,
                ))
            }
            Some("--import-dir") => {
                import = Some(PathBuf::from(
                    args.next().ok_or("--import-dir benötigt einen Ordner.")?,
                ))
            }
            Some("--tracker") => tracker = true,
            Some("--once") => once = true,
            Some("--check-data") => check = true,
            Some("--installed") => installed = true,
            Some("--tray") => minimized = true,
            Some("--snapshot") => {
                take_snapshot = Some(PathBuf::from(
                    args.next().ok_or("--snapshot benötigt einen Dateipfad.")?,
                ))
            }
            _ => {
                return Err(format!("Unbekanntes Argument: {}", argument.to_string_lossy()).into());
            }
        }
    }
    let default_location = directory.is_none();
    if installed && default_location {
        return Err("Die installierte Arbeitszeit benötigt ihren Datenordner.".into());
    }
    let store = Store::new(match directory {
        Some(path) => path,
        None => platform::default_dir()?,
    })?;
    let legacy_directory = [
        "ArbeitszeitTracker.exe",
        "ArbeitszeitAnzeige.exe",
        "Arbeitszeit.ps1",
        "ArbeitszeitAnzeige.hta",
    ]
    .iter()
    .any(|name| store.path().join(name).exists());
    if check {
        let _legacy = if installed && legacy_directory {
            Some(platform::legacy_tracker_lock()?)
        } else {
            None
        };
        let _data = platform::data_lock()?;
        let days = store.days()?;
        let entries = store.entries()?;
        store.todos()?;
        let settings = store.preferences()?;
        let now = Local::now().naive_local();
        let state = store.session(now, &settings)?;
        println!(
            "{} Tageszeilen, {} Tätigkeiten, {} offene Exporte",
            days.rows.len(),
            entries.len(),
            state.pending_days.len()
        );
        return Ok(());
    }
    if !installed && legacy_directory {
        return Err(io::Error::other("Dieser Ordner gehört zur installierten PowerShell-Version. Nutze --import-dir, um die Daten in einen eigenen Rust-Datenordner zu übernehmen.").into());
    }
    if let Some(source) = import {
        let _guard = platform::data_lock()?;
        if store.bootstrap(&source)? == 0 {
            return Err(
                io::Error::other("Im Quellordner wurden keine Arbeitszeitdaten gefunden.").into(),
            );
        }
    } else if default_location && !tracker && !once {
        let _guard = platform::data_lock()?;
        if ![
            "Arbeitszeiten.csv",
            "Arbeitszeit_Taetigkeiten.csv",
            "taetigkeiten.json",
            "state.json",
            "settings.json",
            "todos.json",
        ]
        .iter()
        .any(|name| store.path().join(name).exists())
            && let Some(source) = platform::legacy_dir()
        {
            store.bootstrap(&source)?;
        }
    }
    if tracker || once {
        return track(&store, once, installed && legacy_directory);
    }

    let _gui = platform::Mutex::acquire(store.path(), "Oberflaeche", 0)?.ok_or_else(|| {
        io::Error::other("Die Arbeitszeit-Anzeige für diesen Ordner ist bereits geöffnet.")
    })?;
    ui::launch(store, take_snapshot, minimized, installed)
}

fn main() {
    if let Err(error) = run() {
        if std::env::args_os().any(|value| {
            matches!(
                value.to_str(),
                Some("--check-data" | "--once" | "--tracker" | "--snapshot" | "--tray")
            )
        }) {
            eprintln!("{error}");
        } else {
            platform::show_error(error.as_ref());
        }
        std::process::exit(1);
    }
}
