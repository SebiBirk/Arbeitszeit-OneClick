#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod event_log;
mod model;
mod paths;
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
    let waiting_without_activity = waiting_for_start && state.start_candidate_at.is_empty();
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
    let still_waiting = waiting_without_activity
        && state.start_pending
        && state.start_candidate_at.is_empty()
        && !state.manual_pause_active;
    if !still_waiting || changed_day || resuming || export_today {
        store.save_session(&state)?;
    }

    let activity_export = store.export_entries_if_needed();
    let mut due: Vec<_> = state.pending_days.iter().collect();
    let started_work = !state.start_pending && (waiting_for_start || changed_day);
    if (export_today || started_work) && (!state.start_pending || !state.note.is_empty()) {
        due.push(&state);
    }
    if !due.is_empty() {
        let entries = store.entries()?;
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
    let _lifecycle = event_log::Lifecycle::start(store, "tracker");
    let error_file = store.path().join("rust-tracker-error.txt");
    let _legacy_guard = if shares_legacy_directory {
        match platform::legacy_tracker_lock() {
            Ok(guard) => Some(guard),
            Err(error) => {
                event_log::record(store, "tracker", "legacy_tracker_active");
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
    let mut checked_csv = false;
    loop {
        if !once {
            let _parents = paths::file_path(&stop_file)?;
            if stop_file.is_file() {
                fs::remove_file(&stop_file)?;
                return track_once(store, resuming, true)?.activity_export;
            }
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
        let error = error.or_else(|| {
            if checked_csv {
                return None;
            }
            let result = platform::data_lock().and_then(|_guard| store.protect_existing_csv());
            checked_csv = result.is_ok();
            result.err()
        });
        if let Some(error) = error {
            let message = error.to_string();
            if last_error != message {
                event_log::record(store, "tracker", "checkpoint_failed");
                let _ = store::write_if_changed(
                    &error_file,
                    "Die Arbeitszeitdaten konnten nicht vollständig gespeichert werden.".as_bytes(),
                );
                last_error = message;
            }
        } else {
            if paths::file_path(&error_file).is_ok() && error_file.is_file() {
                let _ = fs::remove_file(&error_file);
            }
            if !last_error.is_empty() {
                event_log::record(store, "tracker", "checkpoint_recovered");
            }
            last_error.clear();
        }
        thread::sleep(Duration::from_secs(interval));
    }
}

fn run() -> Result<()> {
    platform::restrict_dll_search()?;
    let mut directory = None;
    let mut import = None;
    let mut import_only = false;
    let mut tracker = false;
    let mut once = false;
    let mut check = false;
    let mut installed = false;
    let mut managed = false;
    let mut minimized = false;
    let mut login = false;
    let mut stop_tracker = false;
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
            Some("--import-only") => import_only = true,
            Some("--once") => once = true,
            Some("--check-data") => check = true,
            Some("--installed") => installed = true,
            Some("--managed") => managed = true,
            Some("--tray") => minimized = true,
            Some("--login") => login = true,
            Some("--stop-tracker") => stop_tracker = true,
            _ => {
                return Err(format!("Unbekanntes Argument: {}", argument.to_string_lossy()).into());
            }
        }
    }
    if login && !platform::autostart_allowed() {
        return Ok(());
    }
    if import_only && import.is_none() {
        return Err("--import-only benötigt --import-dir.".into());
    }
    let default_location = directory.is_none();
    if installed && !managed && default_location {
        return Err("Die installierte Arbeitszeit benötigt ihren Datenordner.".into());
    }
    let store = Store::new(match directory {
        Some(path) => path,
        None if managed => store::managed_data_dir()?,
        None => platform::default_dir()?,
    })?;
    installed |= managed;
    if stop_tracker {
        if platform::Mutex::acquire(store.path(), "Tracker", 0)?.is_none() {
            store::atomic_write(&store.path().join("rust-tracker.stop"), |_| Ok(()))?;
            platform::Mutex::acquire(store.path(), "Tracker", 70_000)?
                .ok_or("Die Arbeitszeiterfassung wurde noch nicht beendet.")?;
        }
        return Ok(());
    }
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
        event_log::record(&store, "data", "import_completed");
        if import_only {
            return Ok(());
        }
    } else if default_location && !managed && !tracker && !once {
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
            if store.bootstrap(&source)? > 0 {
                event_log::record(&store, "data", "import_completed");
            }
        }
    }
    if tracker || once {
        return track(&store, once, installed && legacy_directory);
    }

    let _gui = platform::Mutex::acquire(store.path(), "Oberflaeche", 0)?.ok_or_else(|| {
        io::Error::other("Die Arbeitszeit-Anzeige für diesen Ordner ist bereits geöffnet.")
    })?;
    let _lifecycle = event_log::Lifecycle::start(&store, "ui");
    let result = ui::launch(store.clone(), minimized || login, installed);
    if result.is_err() {
        event_log::record(&store, "ui", "startup_failed");
    }
    result
}

fn main() {
    if let Err(error) = run() {
        if std::env::args_os().any(|value| {
            matches!(
                value.to_str(),
                Some(
                    "--check-data"
                        | "--once"
                        | "--tracker"
                        | "--stop-tracker"
                        | "--tray"
                        | "--login"
                        | "--import-only"
                )
            )
        }) {
            eprintln!("{error}");
        } else {
            platform::show_error(error.as_ref());
        }
        std::process::exit(1);
    }
}
