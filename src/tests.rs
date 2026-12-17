use crate::{
    model,
    store::{Store, field, session_from_row},
    track_once,
};
use chrono::{Duration, Local, NaiveDateTime};
use std::{fs, os::windows::fs::OpenOptionsExt};

fn at(value: &str) -> NaiveDateTime {
    model::timestamp(value).unwrap()
}

#[test]
fn daily_activity_balance_counts_all_entries_for_the_selected_day() {
    let day = model::date("2026-12-04").unwrap();
    let entry = |date: &str, hours| model::Entry {
        id: String::new(),
        datum: date.into(),
        erfasst_am: String::new(),
        stunden: hours,
        projekt: String::new(),
        beschreibung: String::new(),
    };
    let entries = [
        entry("2026-12-03", 8.0),
        entry("2026-12-04", 0.25),
        entry("04.12.2026", 0.5),
        entry("2026-12-04", 0.75),
        entry("2026-12-04", 1.0),
        entry("2026-12-04", 1.5),
        entry("2026-12-05", 7.0),
    ];
    assert_eq!(
        model::daily_activity_balance(&entries, day, 19_800),
        (14_400, 5_400)
    );
    assert_eq!(
        model::daily_activity_balance(&entries, day, 10_800),
        (14_400, 0)
    );
    assert_eq!(model::daily_activity_balance(&[], day, 5_400), (0, 5_400));
}

#[test]
fn activity_project_choices_use_current_projects_from_todos() {
    use crate::todos::ListKind;
    let directory = tempfile::tempdir().unwrap();
    let store = Store::new(directory.path().to_owned()).unwrap();
    assert!(store.todos().unwrap().project_names().is_empty());
    let mut tasks = store.todos().unwrap();
    let first = tasks
        .edit_list(None, "Zentrale", ListKind::Project)
        .unwrap();
    tasks
        .edit_list(None, "Aufgaben ohne Projekt", ListKind::TaskList)
        .unwrap();
    tasks.edit_list(None, "a-Team", ListKind::Project).unwrap();
    store.save_todos(&tasks).unwrap();
    assert_eq!(
        store.todos().unwrap().project_names(),
        ["a-Team", "Zentrale"]
    );
    tasks
        .edit_list(Some(first), "Umgestellt", ListKind::TaskList)
        .unwrap();
    store.save_todos(&tasks).unwrap();
    assert_eq!(store.todos().unwrap().project_names(), ["a-Team"]);
}

#[test]
fn todo_reminders_only_include_pending_items_and_can_be_rescheduled() {
    use crate::todos::{ListKind, Todos};
    let mut tasks = Todos::default();
    let list = tasks.edit_list(None, "Ablage", ListKind::Project).unwrap();
    assert!(tasks.edit_list(None, "ablage", ListKind::Project).is_err());
    let other = tasks.edit_list(None, "Ablage", ListKind::TaskList).unwrap();
    let now = at("2026-12-01T10:00:00");
    for (title, offset, remind) in [
        ("Jetzt", 0, true),
        ("Später", 60, true),
        ("Leise", -60, false),
        ("Erledigt", -60, true),
    ] {
        tasks
            .edit_todo(
                None,
                list,
                title,
                Some(now + Duration::seconds(offset)),
                remind,
            )
            .unwrap();
    }
    tasks.items[3].done = true;
    assert_eq!(
        tasks
            .due_reminders(now)
            .iter()
            .map(|todo| todo.title.as_str())
            .collect::<Vec<_>>(),
        ["Jetzt"]
    );
    assert!(tasks.remove_list(list).is_err());
    assert!(
        tasks
            .edit_todo(None, list, "Ohne Datum", None, true)
            .is_err()
    );
    tasks.items[0].reminded = true;
    let id = tasks.items[0].id;
    tasks
        .edit_todo(Some(id), other, "Nur umbenannt", Some(now), true)
        .unwrap();
    assert!(tasks.due_reminders(now).is_empty());
    tasks
        .edit_todo(
            Some(id),
            other,
            "Neu geplant",
            Some(now - Duration::minutes(1)),
            true,
        )
        .unwrap();
    assert_eq!(tasks.due_reminders(now)[0].title, "Neu geplant");
}

#[test]
fn todo_lists_survive_reopening_and_portable_import() {
    let source = tempfile::tempdir().unwrap();
    let store = Store::new(source.path().to_owned()).unwrap();
    let mut tasks = store.todos().unwrap();
    assert!(tasks.lists.is_empty());
    let list = tasks
        .edit_list(None, "Frühschicht", crate::todos::ListKind::TaskList)
        .unwrap();
    tasks
        .edit_todo(None, list, "Übergabe prüfen", None, false)
        .unwrap();
    tasks.items[0].done = true;
    store.save_todos(&tasks).unwrap();
    let target = tempfile::tempdir().unwrap();
    let restored = Store::new(target.path().to_owned()).unwrap();
    assert_eq!(restored.bootstrap(store.path()).unwrap(), 1);
    let tasks = restored.todos().unwrap();
    assert_eq!(tasks.lists[0].name, "Frühschicht");
    assert_eq!(tasks.items[0].title, "Übergabe prüfen");
    assert!(tasks.items[0].done);
}

#[test]
fn report_compacts_legacy_pause_fragments_and_marks_incomplete_records() {
    let day = model::date("09.11.2026").unwrap();
    let history = std::collections::BTreeMap::from([(day, [
        ("Start", "06:20:06"), ("Ende", "16:01:28"), ("Netto", "07:46:18"), ("Pause_Gesamt", "01:55:09"),
        ("Pausen_Zeitraeume", "11:50-11:55 (Manuell); 11:55-11:55 (Mittag); 11:55-11:55 (Manuell); 11:55-11:56 (Manuell); 11:56-11:57 (Manuell); 11:55-11:57 (Mittag)"),
    ].into_iter().map(|(key,value)| (key.to_owned(),value.to_owned())).collect())]);
    let html = crate::report::render(
        day,
        day.succ_opt().unwrap(),
        "November",
        40.0,
        &history,
        &model::Session::default(),
        &[],
    )
    .unwrap();
    assert!(html.contains("11:50:00–11:57:00 (Manuell)"));
    assert!(html.contains("11:55:00–11:57:00 (Mittag)"));
    assert!(!html.contains("11:55:00–11:55:00"));
    assert!(html.contains("Pausenangaben prüfen"));
    assert!(html.contains("01:55:09"));
    assert!(html.contains("07:46:18"));
    assert!(html.contains("1 Werktag ohne erfasste Arbeitszeit"));
    assert!(html.contains("Kalendersoll 16,00 h"));
}

#[test]
fn automatic_pause_does_not_count_a_manual_pause_again() {
    let mut state = model::Session::new(at("2026-11-09T12:05:00"));
    state.add_pause(
        "Manual",
        "Manuell",
        at("2026-11-09T11:55:00"),
        at("2026-11-09T12:05:00"),
    );
    state.add_pause(
        "Noon",
        "Mittag",
        at("2026-11-09T11:58:00"),
        at("2026-11-09T12:07:00"),
    );
    assert_eq!(state.pause_by_key()["Manual"], 600);
    assert_eq!(state.pause_by_key()["Noon"], 120);
    assert_eq!(state.pause_total(), 720);
    assert!(!model::pauses_overlap(&state.pause_intervals));
}

fn running_last(last: NaiveDateTime) -> model::Session {
    model::Session {
        start_time: "23:00:00".into(),
        end_time: "23:59:58".into(),
        gross_seconds: 3598.0,
        start_pending: false,
        ..model::Session::new(last)
    }
}

#[test]
fn splits_running_shift_without_losing_seconds() {
    let mut state = running_last(at("2026-08-27T23:59:58"));
    model::advance(
        &mut state,
        at("2026-08-28T00:00:03"),
        Duration::seconds(1),
        &model::Preferences::default(),
    );
    assert_eq!(state.start_time, "00:00:00");
    assert_eq!(state.net(), 3);
    assert_eq!(state.pending_days[0].net(), 3600);
    assert_eq!(state.pending_days[0].end_time, "23:59:59");
}

#[test]
fn running_pause_keeps_its_duration_across_midnight() {
    let last = at("2026-08-27T23:59:58");
    let mut state = running_last(last);
    state.toggle_manual_pause(last);
    model::advance(
        &mut state,
        at("2026-08-28T00:00:03"),
        Duration::seconds(70),
        &model::Preferences::default(),
    );
    assert!(state.manual_pause_active);
    assert_eq!(state.manual_pause_seconds, 3.0);
    assert_eq!(state.pending_days[0].manual_pause_seconds, 2.0);
    assert_eq!(state.net(), 0);
}

#[test]
fn confirms_first_activity_just_before_midnight() {
    let last = at("2026-08-27T23:59:58");
    let mut state = model::Session::new(last);
    state.start_candidate_at = model::stamp(last);
    model::advance(
        &mut state,
        at("2026-08-28T00:00:03"),
        Duration::seconds(1),
        &model::Preferences::default(),
    );
    assert_eq!(state.pending_days[0].net(), 2);
    assert_eq!(state.net(), 3);
}

#[test]
fn standby_does_not_create_hours_at_midnight_or_auto_pause() {
    let mut state = running_last(at("2026-08-27T23:59:58"));
    let settings = model::Preferences::default();
    model::advance(
        &mut state,
        at("2026-08-28T08:00:00"),
        Duration::seconds(1),
        &settings,
    );
    assert!(state.start_pending);
    assert_eq!(state.pending_days[0].gross_seconds, 3598.0);
    let mut state = running_last(at("2026-08-27T08:00:00"));
    state.start_time = "08:00:00".into();
    model::advance(
        &mut state,
        at("2026-08-27T09:10:00"),
        Duration::minutes(15),
        &settings,
    );
    assert_eq!(state.gross_seconds, 3603.0);
    assert_eq!(state.pause_total(), 5);
}

#[test]
fn imports_older_csv_keeps_unknown_columns_and_preserves_input_files() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let daily = b"\xef\xbb\xbfDatum;Start;Ende;Brutto;Netto;Pause_Gesamt;Alte_Spalte\r\n27.08.2026;08:00;16:00;08:00:00;07:30:00;00:30:00;bleibt\r\n";
    let activities = b"\xef\xbb\xbfId;Datum;ErfasstAm;Stunden;Projekt;Beschreibung\r\n123;27.08.2026;2026-08-27T13:00:00;1,25;42;Dokumentation\r\n";
    fs::write(source.path().join("Arbeitszeiten.csv"), daily).unwrap();
    fs::write(
        source.path().join("Arbeitszeit_Taetigkeiten.csv"),
        activities,
    )
    .unwrap();
    let store = Store::new(target.path().to_owned()).unwrap();
    assert_eq!(store.bootstrap(source.path()).unwrap(), 2);
    assert!(store.bootstrap(source.path()).is_err());
    let entries = store.entries().unwrap();
    assert_eq!(entries[0].stunden, 1.25);
    assert_eq!(entries[0].datum, "2026-08-27");
    let prefs = store.preferences().unwrap();
    let mut state = session_from_row(
        &store.days().unwrap().rows[0],
        at("2026-11-30T13:00:00"),
        &prefs,
    );
    assert_eq!(state.net(), 27_000);
    state.note = "Geprüft".into();
    store.write_days(&[&state], &prefs, &entries).unwrap();
    let days = store.days().unwrap();
    assert_eq!(days.rows.len(), 1);
    assert_eq!(field(&days.rows[0], "Alte_Spalte"), "bleibt");
    assert_eq!(field(&days.rows[0], "Taetigkeiten_Stunden"), "1,25");
    assert_eq!(
        fs::read(source.path().join("Arbeitszeiten.csv")).unwrap(),
        daily
    );
    assert_eq!(
        fs::read(source.path().join("Arbeitszeit_Taetigkeiten.csv")).unwrap(),
        activities
    );
}

#[test]
fn legacy_state_pause_intervals_are_not_counted_twice() {
    let mut state = running_last(at("2026-08-27T23:59:58"));
    let start = at("2026-08-27T23:05:00");
    let end = at("2026-08-27T23:20:00");
    let mut imported = model::Pause::new("Imported", "Manuell", start, end);
    imported.kind = "Imported".into();
    state.pause_intervals.push(imported);
    state.manual_pause_seconds = 900.0;
    assert_eq!(state.pause_total(), 900);
}

#[test]
fn locked_csv_retains_pending_day_until_next_run() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::new(directory.path().to_owned()).unwrap();
    let csv = store.path().join("Arbeitszeiten.csv");
    fs::write(&csv, b"Datum;Start;Ende;Netto\r\n").unwrap();
    let now = Local::now().naive_local();
    let mut state = model::Session::new(now);
    state
        .pending_days
        .push(running_last(at("2026-08-27T23:59:58")));
    store.save_session(&state).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&csv)
        .unwrap();
    assert!(track_once(&store, true, false).is_err());
    assert_eq!(
        store
            .session(now, &store.preferences().unwrap())
            .unwrap()
            .pending_days
            .len(),
        1
    );
    drop(lock);
    track_once(&store, true, false).unwrap();
    track_once(&store, true, false).unwrap();
    let past = store.days().unwrap();
    let restored: Vec<_> = past
        .rows
        .iter()
        .filter(|row| field(row, "Datum") == "2026-08-27")
        .collect();
    assert_eq!(restored.len(), 1);
    assert_eq!(field(restored[0], "Netto"), "00:59:58");
    assert!(
        store
            .session(now, &store.preferences().unwrap())
            .unwrap()
            .pending_days
            .is_empty()
    );
}

#[test]
fn tracker_checkpoints_without_rewriting_daily_csv_between_exports() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::new(directory.path().to_owned()).unwrap();
    let csv = store.path().join("Arbeitszeiten.csv");
    let original = b"Datum;Start;Ende;Netto\r\n";
    fs::write(&csv, original).unwrap();

    let now = Local::now().naive_local();
    let mut state = model::Session::new(now - Duration::seconds(2));
    state.date = now.date().to_string();
    state.start_pending = false;
    state.start_time = "00:00:00".into();
    store.save_session(&state).unwrap();

    track_once(&store, false, false).unwrap();
    assert_eq!(fs::read(&csv).unwrap(), original);
    assert!(
        store
            .session(now, &store.preferences().unwrap())
            .unwrap()
            .gross_seconds
            >= 2.0
    );

    track_once(&store, false, true).unwrap();
    assert_eq!(store.days().unwrap().rows.len(), 1);
}

#[test]
fn locked_activity_export_retries_from_json() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::new(directory.path().to_owned()).unwrap();
    let csv = store.path().join("Arbeitszeit_Taetigkeiten.csv");
    fs::write(&csv, b"Id;Datum;ErfasstAm;Stunden;Projekt;Beschreibung\r\n").unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&csv)
        .unwrap();
    let item = model::Entry {
        id: "456".into(),
        datum: "2026-08-27".into(),
        erfasst_am: "2026-08-27T14:00:00".into(),
        stunden: 1.75,
        projekt: "42".into(),
        beschreibung: "Schichtbericht".into(),
    };
    store.save_entries(&[item]).unwrap();
    assert!(
        fs::read(store.path().join("taetigkeiten.json"))
            .unwrap()
            .starts_with(b"\xef\xbb\xbf")
    );
    assert!(store.export_entries_if_needed().is_err());
    drop(lock);
    store.export_entries_if_needed().unwrap();
    let exported = crate::store::Table::read(&csv).unwrap();
    assert_eq!(field(&exported.rows[0], "Stunden"), "1,75");
}

#[test]
fn csv_protects_formula_text_and_round_trips_original_values() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("export.csv");
    let table = crate::store::Table {
        headers: vec!["Notiz".into(), "=AlterSpaltenname".into(), "Stunden".into()],
        rows: vec![
            [
                ("Notiz".into(), "  =Beispiel".into()),
                ("=AlterSpaltenname".into(), "'=Original".into()),
                ("Stunden".into(), "-1,25".into()),
            ]
            .into_iter()
            .collect(),
            [
                ("Notiz".into(), "\t@Beispiel".into()),
                ("=AlterSpaltenname".into(), "＋Beispiel".into()),
                ("Stunden".into(), "1,25".into()),
            ]
            .into_iter()
            .collect(),
        ],
    };
    table.write(&file).unwrap();
    let bytes = fs::read(&file).unwrap();
    let csv = String::from_utf8_lossy(&bytes);
    assert!(csv.contains("\"'=AlterSpaltenname\""));
    assert!(csv.contains("\"'  =Beispiel\""));
    assert!(csv.contains("\"'\t@Beispiel\""));
    assert!(csv.contains("\"'＋Beispiel\""));
    assert!(csv.contains("\"-1,25\""));
    let recovered = crate::store::Table::read(&file).unwrap();
    assert_eq!(recovered.headers, table.headers);
    assert_eq!(recovered.rows, table.rows);
    recovered.write(&file).unwrap();
    assert_eq!(fs::read(file).unwrap(), bytes);
}

#[test]
fn data_access_rejects_traversal_and_alternate_streams() {
    let directory = tempfile::tempdir().unwrap();
    assert!(Store::new(directory.path().join("nested").join("..")).is_err());
    assert!(
        crate::store::atomic_write(&directory.path().join("state.json:stream"), |_| Ok(()))
            .is_err()
    );
    assert!(Store::new(r"\\server\share\Arbeitszeit".into()).is_err());
}
