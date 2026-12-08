use crate::{
    model::{
        Entry, PauseWindow, Preferences, Session, advance, clock, comma, date, decimal, duration,
        duration_seconds, stamp, time,
    },
    platform,
    store::{Result, Row, Store, atomic_write, field, session_from_row},
};
use chrono::{Datelike, Duration, Local, NaiveDate};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Vec2,
};
use std::{collections::BTreeMap, fs, io, path::PathBuf, sync::mpsc, time::Instant};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

const WEEKDAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
const MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

#[derive(Clone, Copy)]
struct Paint {
    background: Color32,
    sidebar: Color32,
    surface: Color32,
    inset: Color32,
    line: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    blue: Color32,
    warning: Color32,
    action: Color32,
    action_text: Color32,
}

impl Paint {
    fn new(dark: bool) -> Self {
        let rgb = Color32::from_rgb;
        if dark {
            Self {
                background: rgb(12, 19, 31),
                sidebar: rgb(16, 25, 40),
                surface: rgb(22, 33, 50),
                inset: rgb(28, 42, 61),
                line: rgb(44, 60, 82),
                text: rgb(239, 246, 255),
                muted: rgb(155, 176, 199),
                accent: rgb(92, 231, 189),
                blue: rgb(134, 168, 255),
                warning: rgb(255, 195, 117),
                action: rgb(92, 231, 189),
                action_text: rgb(12, 40, 35),
            }
        } else {
            Self {
                background: rgb(239, 244, 250),
                sidebar: rgb(248, 251, 255),
                surface: Color32::WHITE,
                inset: rgb(232, 241, 249),
                line: rgb(204, 218, 231),
                text: rgb(20, 39, 61),
                muted: rgb(70, 93, 120),
                accent: rgb(0, 115, 86),
                blue: rgb(44, 86, 175),
                warning: rgb(148, 77, 12),
                action: rgb(0, 107, 81),
                action_text: Color32::WHITE,
            }
        }
    }

    fn panel(self) -> Frame {
        Frame::new()
            .fill(self.surface)
            .stroke(Stroke::new(1_f32, self.line))
            .corner_radius(17)
            .inner_margin(19)
    }

    fn button(self, text: &str) -> egui::Button<'_> {
        egui::Button::new(RichText::new(text).color(self.action_text).strong())
            .fill(self.action)
            .stroke(Stroke::NONE)
            .corner_radius(8)
            .min_size(Vec2::new(110.0, 35.0))
    }

    fn subdued(self, text: &str) -> RichText {
        RichText::new(text).color(self.muted)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Today,
    History,
    Projects,
    Todos,
    Settings,
}

#[derive(Default)]
struct ActivityForm {
    id: Option<String>,
    day: String,
    project: String,
    available_projects: Vec<String>,
    project_load_error: Option<String>,
    description: String,
    hours: String,
    delete: bool,
}

impl ActivityForm {
    fn show(
        &mut self,
        ctx: &egui::Context,
        paint: Paint,
        warning: Option<&str>,
    ) -> (bool, Option<bool>) {
        let mut visible = true;
        let mut action = None;
        let title = if self.id.is_some() {
            "Tätigkeit bearbeiten"
        } else {
            "Tätigkeit erfassen"
        };
        let style = ctx.style();
        let frame = Frame::window(&style);
        let bounds = ctx.content_rect().shrink(12.0);
        let title_height = ctx
            .fonts_mut(|fonts| fonts.row_height(&egui::TextStyle::Heading.resolve(&style)))
            .max(style.spacing.interact_size.y);
        let max_size = (bounds.size()
            - frame.total_margin().sum()
            - egui::vec2(
                0.0,
                title_height + frame.inner_margin.sum().y + frame.stroke.width,
            ))
        .max(Vec2::ZERO);
        egui::Window::new(title)
            .id(egui::Id::new("activity-editor"))
            .open(&mut visible)
            .frame(frame)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .constrain_to(bounds)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .default_size(egui::vec2(610.0, 360.0).min(max_size))
            .min_size(egui::vec2(280.0, 120.0).min(max_size))
            .max_size(max_size)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.label("Beschreibung");
                ui.add(
                    egui::TextEdit::multiline(&mut self.description)
                        .desired_rows(7)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);
                ui.label("Projekt");
                ui.add(
                    egui::TextEdit::singleline(&mut self.project)
                        .hint_text("Projektname oder Projektnummer")
                        .desired_width(f32::INFINITY),
                );
                ui.add_enabled_ui(!self.available_projects.is_empty(), |ui| {
                    egui::ComboBox::from_id_salt("activity-project")
                        .selected_text("Projekt auswählen")
                        .height(230.0)
                        .show_ui(ui, |ui| {
                            for name in &self.available_projects {
                                if ui.selectable_label(&self.project == name, name).clicked() {
                                    self.project.clone_from(name);
                                    ui.close();
                                }
                            }
                        });
                })
                .response
                .on_disabled_hover_text("Unter Aufgaben ein Projekt anlegen.");
                if let Some(error) = &self.project_load_error {
                    ui.label(
                        RichText::new(format!("Projektauswahl nicht verfügbar: {error}"))
                            .color(paint.warning),
                    );
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label("Datum");
                        ui.add(egui::TextEdit::singleline(&mut self.day).desired_width(98.0));
                    });
                    ui.vertical(|ui| {
                        ui.label("Stunden");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.hours)
                                .hint_text("z. B. 1,5")
                                .desired_width(90.0),
                        );
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(paint.button("Speichern")).clicked() {
                        action = Some(false);
                    }
                    if self.id.is_some() {
                        if self.delete {
                            if ui
                                .button(RichText::new("Löschen bestätigen").color(paint.warning))
                                .clicked()
                            {
                                action = Some(true);
                            }
                        } else if ui.button("Löschen").clicked() {
                            self.delete = true;
                        }
                    }
                });
                if let Some(message) = warning {
                    ui.label(RichText::new(message).color(paint.warning));
                }
            });
        (visible, action)
    }
}

#[cfg(test)]
mod activity_dialog_tests {
    use super::*;

    #[test]
    fn activity_dialog_stays_inside_the_viewport_without_growing() {
        let ctx = egui::Context::default();
        let mut form = ActivityForm {
            available_projects: vec!["Projekt mit einem längeren Namen".into()],
            ..ActivityForm::default()
        };
        for (size, scale, editing) in [
            (egui::vec2(1120.0, 780.0), 1.25, false),
            (egui::vec2(450.0, 300.0), 2.0, true),
        ] {
            form.id = editing.then(|| "activity".into());
            let viewport = Rect::from_min_size(Pos2::ZERO, size);
            for _ in 0..40 {
                let mut input = egui::RawInput {
                    screen_rect: Some(viewport),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let _ = ctx.run(input, |ctx| {
                    assert_eq!(form.show(ctx, Paint::new(true), None), (true, None));
                });
            }
            let rect = ctx
                .memory(|memory| memory.area_rect(egui::Id::new("activity-editor")))
                .expect("activity dialog was rendered");
            assert!(viewport.shrink(8.0).contains_rect(rect), "{rect:?}");
            assert!(rect.width() <= 650.0, "{rect:?}");
        }
    }
}

struct PauseForm {
    key: String,
    start: String,
    end: String,
}

struct DayForm {
    day: NaiveDate,
    start: String,
    end: String,
    note: String,
    pauses: Vec<PauseForm>,
    imported_remainders: BTreeMap<String, i64>,
    preserve_imported_total: bool,
    review_pauses: bool,
    error: String,
}

enum TrayAction {
    Open,
    OpenTodos,
    Quit,
    StopTracking,
}

struct App {
    store: Store,
    settings: Preferences,
    draft: Preferences,
    state: Session,
    history: BTreeMap<NaiveDate, Row>,
    entries: Vec<Entry>,
    todos: todos::TodoPanel,
    page: Page,
    activity: ActivityForm,
    activity_editor: bool,
    day_editor: Option<DayForm>,
    month: NaiveDate,
    search: String,
    project: Option<String>,
    only_month: bool,
    autostart: bool,
    installed: bool,
    message: Option<(String, bool)>,
    health: String,
    last_refresh: Instant,
    target_notice: String,
    tray: Option<TrayIcon>,
    tray_actions: Option<mpsc::Receiver<TrayAction>>,
    exiting: bool,
    snapshot: Option<PathBuf>,
    snapshot_frame: u8,
    shown: bool,
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn month_start(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap()
}

fn week_start(day: NaiveDate) -> NaiveDate {
    day - Duration::days(i64::from(day.weekday().num_days_from_monday()))
}

fn month_label(month: NaiveDate) -> String {
    format!("{} {}", MONTHS[month.month0() as usize], month.year())
}

fn hours_text(seconds: i64) -> String {
    format!("{} h", comma(seconds as f64 / 3600.0))
}

fn signed_hours(seconds: i64) -> String {
    format!(
        "{}{}",
        if seconds < 0 { "−" } else { "+" },
        hours_text(seconds.abs())
    )
}

fn setup_tray(ctx: &egui::Context) -> Result<(TrayIcon, mpsc::Receiver<TrayAction>)> {
    let menu = Menu::new();
    let open = MenuItem::new("Arbeitszeit öffnen", true, None);
    let tasks = MenuItem::new("Aufgaben öffnen", true, None);
    let close = MenuItem::new("Anzeige beenden", true, None);
    let stop = MenuItem::new("Erfassung und Anzeige beenden", true, None);
    menu.append_items(&[&open, &tasks, &close, &stop])?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("Arbeitszeit")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(Icon::from_rgba(platform::icon_rgba(), 32, 32)?)
        .build()?;
    let (sender, receiver) = mpsc::channel();
    let click_sender = sender.clone();
    let click_ctx = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = click_sender.send(TrayAction::Open);
            click_ctx.request_repaint();
        }
    }));
    let open_id = open.id().clone();
    let tasks_id = tasks.id().clone();
    let close_id = close.id().clone();
    let stop_id = stop.id().clone();
    let menu_ctx = ctx.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let action = if event.id == open_id {
            Some(TrayAction::Open)
        } else if event.id == tasks_id {
            Some(TrayAction::OpenTodos)
        } else if event.id == close_id {
            Some(TrayAction::Quit)
        } else if event.id == stop_id {
            Some(TrayAction::StopTracking)
        } else {
            None
        };
        if let Some(action) = action {
            let _ = sender.send(action);
            menu_ctx.request_repaint();
        }
    }));
    Ok((tray, receiver))
}

pub fn launch(
    store: Store,
    snapshot: Option<PathBuf>,
    minimized: bool,
    installed: bool,
) -> Result<()> {
    let settings = store.preferences()?;
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1120.0, 780.0])
        .with_min_inner_size([820.0, 590.0])
        .with_visible(!minimized)
        .with_icon(egui::IconData {
            rgba: platform::icon_rgba(),
            width: 32,
            height: 32,
        });
    if settings.always_on_top {
        viewport = viewport.with_always_on_top();
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Arbeitszeit",
        options,
        Box::new(move |creation| {
            let now = Local::now().naive_local();
            let state = store.session(now, &settings)?;
            let mut app = App {
                store,
                draft: settings.clone(),
                settings,
                state,
                history: BTreeMap::new(),
                entries: Vec::new(),
                todos: todos::TodoPanel::default(),
                page: Page::Today,
                activity: ActivityForm::default(),
                activity_editor: false,
                day_editor: None,
                month: month_start(now.date()),
                search: String::new(),
                project: None,
                only_month: true,
                autostart: platform::autostart_enabled(installed),
                installed,
                message: None,
                health: String::new(),
                last_refresh: Instant::now(),
                target_notice: String::new(),
                tray: None,
                tray_actions: None,
                exiting: false,
                snapshot,
                snapshot_frame: 0,
                shown: !minimized,
            };
            if app.snapshot.is_none() {
                platform::start_tracker(app.store.path(), installed)?;
                if let Ok((tray, receiver)) = setup_tray(&creation.egui_ctx) {
                    app.tray = Some(tray);
                    app.tray_actions = Some(receiver);
                } else if minimized {
                    app.shown = true;
                    creation
                        .egui_ctx
                        .send_viewport_cmd(egui::ViewportCommand::Visible(true));
                }
            }
            app.style(&creation.egui_ctx);
            app.refresh();
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| io::Error::other(error.to_string()).into())
}

impl App {
    fn paint(&self) -> Paint {
        Paint::new(self.settings.theme != "Light")
    }

    fn style(&self, ctx: &egui::Context) {
        let dark = self.settings.theme != "Light";
        let paint = self.paint();
        let mut style = (*ctx.style()).clone();
        style.visuals = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        style.visuals.override_text_color = Some(paint.text);
        style.visuals.panel_fill = paint.background;
        style.visuals.window_fill = paint.surface;
        style.visuals.extreme_bg_color = paint.background;
        style.visuals.faint_bg_color = paint.inset;
        style.visuals.selection.bg_fill = paint.inset;
        style.visuals.selection.stroke = Stroke::new(1_f32, paint.accent);
        for widget in [
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
        ] {
            widget.bg_fill = paint.inset;
            widget.weak_bg_fill = paint.inset;
            widget.bg_stroke = Stroke::new(1_f32, paint.line);
            widget.corner_radius = CornerRadius::same(7);
        }
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, paint.accent);
        style.spacing.item_spacing = Vec2::new(9.0, 8.0);
        style.spacing.button_padding = Vec2::new(10.0, 6.0);
        style.spacing.interact_size.y = 25.0;
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, FontId::proportional(23.0));
        ctx.set_style(style);
    }

    fn refresh(&mut self) {
        let now = Local::now().naive_local();
        let data = (|| -> Result<_> {
            Ok((
                self.store.session(now, &self.settings)?,
                self.store.days()?,
                self.store.entries()?,
            ))
        })();
        match data {
            Ok((state, days, entries)) => {
                self.state = state;
                self.history = days
                    .rows
                    .into_iter()
                    .filter_map(|row| date(field(&row, "Datum")).map(|day| (day, row)))
                    .collect();
                self.entries = entries;
                self.health = fs::read_to_string(self.store.path().join("rust-tracker-error.txt"))
                    .unwrap_or_default();
            }
            Err(error) => self.health = error.to_string(),
        }
        self.last_refresh = Instant::now();
    }

    fn result(&mut self, result: Result<()>, success: &str) {
        self.message = Some(match result {
            Ok(()) => (success.into(), false),
            Err(error) => (error.to_string(), true),
        });
        self.refresh();
    }

    fn start_activity(&mut self, day: NaiveDate) {
        self.open_activity(ActivityForm {
            day: day.format("%d.%m.%Y").to_string(),
            ..ActivityForm::default()
        });
    }

    fn edit_activity(&mut self, entry: &Entry) {
        self.open_activity(ActivityForm {
            id: Some(entry.id.clone()),
            day: date(&entry.datum)
                .map(|day| day.format("%d.%m.%Y").to_string())
                .unwrap_or_default(),
            project: entry.projekt.clone(),
            description: entry.beschreibung.clone(),
            hours: comma(entry.stunden),
            ..ActivityForm::default()
        });
    }

    fn open_activity(&mut self, mut form: ActivityForm) {
        match self.store.todos() {
            Ok(todos) => form.available_projects = todos.project_names(),
            Err(error) => form.project_load_error = Some(error.to_string()),
        }
        self.activity = form;
        self.activity_editor = true;
    }

    fn save_activity(&self, delete: bool) -> Result<()> {
        let _guard = platform::data_lock()?;
        let mut entries = self.store.entries()?;
        if delete {
            entries.retain(|entry| Some(&entry.id) != self.activity.id.as_ref());
        } else {
            let day = date(&self.activity.day)
                .filter(|day| *day <= today())
                .ok_or("Bitte ein gültiges Datum bis heute eingeben.")?;
            let hours = decimal(&self.activity.hours)
                .filter(|hours| (0.01..=24.0).contains(hours))
                .ok_or("Die Dauer muss zwischen 0,01 und 24 Stunden liegen.")?;
            let description = self.activity.description.trim();
            if description.is_empty() {
                return Err("Bitte eine Tätigkeit eingeben.".into());
            }
            let mut item = Entry {
                id: self
                    .activity
                    .id
                    .clone()
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                datum: day.to_string(),
                erfasst_am: stamp(Local::now().naive_local()),
                stunden: (hours * 100.0).round() / 100.0,
                projekt: self.activity.project.trim().into(),
                beschreibung: description.into(),
            };
            if let Some(previous) = entries.iter_mut().find(|entry| entry.id == item.id) {
                item.erfasst_am.clone_from(&previous.erfasst_am);
                *previous = item;
            } else {
                entries.push(item);
            }
        }
        self.store.save_entries(&entries)?;
        // The tracker will retry exports if another program has the CSV open.
        let _ = self.store.export_entries_if_needed(&entries);
        Ok(())
    }

    fn toggle_pause(&mut self) {
        let result = (|| -> Result<()> {
            let _guard = platform::data_lock()?;
            let now = Local::now().naive_local();
            let mut state = self.store.session(now, &self.settings)?;
            advance(&mut state, now, platform::idle(), &self.settings);
            if state.start_pending {
                return Err("Die Erfassung wartet noch auf den Arbeitsbeginn.".into());
            }
            state.toggle_manual_pause(now);
            self.store.save_session(&state)
        })();
        self.result(result, "Pausenstatus aktualisiert");
    }

    fn net_for(&self, day: NaiveDate) -> i64 {
        if date(&self.state.date) == Some(day) {
            self.state.net()
        } else {
            self.history
                .get(&day)
                .map(|row| duration_seconds(field(row, "Netto")))
                .unwrap_or_default()
        }
    }

    fn workday_exists(&self, day: NaiveDate) -> bool {
        if date(&self.state.date) == Some(day) {
            !self.state.start_pending
        } else {
            self.history
                .get(&day)
                .is_some_and(|row| !field(row, "Start").is_empty())
        }
    }

    fn open_day(&mut self, day: NaiveDate) {
        let now = Local::now().naive_local();
        let source = if date(&self.state.date) == Some(day) {
            self.state.clone()
        } else if let Some(row) = self.history.get(&day) {
            session_from_row(row, now, &self.settings)
        } else {
            Session::new(day.and_time(chrono::NaiveTime::MIN))
        };
        let review_pauses = crate::model::pauses_overlap(&source.pause_intervals)
            || self.history.get(&day).is_some_and(|row| {
                crate::model::parse_pause_text(day, field(row, "Pausen_Zeitraeume")).1
            });
        let merged_pauses = crate::model::merge_pause_ranges(&source.pause_intervals);
        let pauses = merged_pauses
            .iter()
            .filter(|pause| pause.kind != "Imported")
            .filter_map(|pause| {
                let (start, end) = pause.bounds()?;
                Some(PauseForm {
                    key: pause.key.clone(),
                    start: clock(start.time()),
                    end: if end.date() != start.date() {
                        "23:59:59".into()
                    } else {
                        clock(end.time())
                    },
                })
            })
            .collect();
        let visible_pauses = Session {
            pause_intervals: merged_pauses,
            ..Session::default()
        }
        .pause_by_key();
        let imported_remainders = source
            .pause_by_key()
            .into_iter()
            .filter_map(|(key, total)| {
                let remainder = total - visible_pauses.get(&key).copied().unwrap_or_default();
                (remainder > 0).then_some((key, remainder))
            })
            .collect();
        self.day_editor = Some(DayForm {
            day,
            start: source.start_time,
            end: source.end_time,
            note: source.note,
            pauses,
            imported_remainders,
            preserve_imported_total: !review_pauses,
            review_pauses,
            error: String::new(),
        });
    }

    fn save_day(&self, form: &DayForm) -> Result<()> {
        let now = Local::now().naive_local();
        let start = time(&form.start).ok_or("Arbeitsbeginn im Format HH:MM eingeben.")?;
        let end = time(&form.end).ok_or("Arbeitsende im Format HH:MM eingeben.")?;
        let start_at = form.day.and_time(start);
        let end_at = form.day.and_time(end);
        if end_at <= start_at || end_at > now {
            return Err(
                "Das Ende muss nach dem Beginn und darf nicht in der Zukunft liegen.".into(),
            );
        }
        let _guard = platform::data_lock()?;
        let mut state = if form.day == now.date() {
            self.store.session(now, &self.settings)?
        } else {
            Session::new(form.day.and_time(start))
        };
        state.extra.retain(|key, _| {
            !(key.starts_with("Pause")
                && (key.ends_with("Seconds") || key.ends_with("CountedUntil")))
        });
        state.pause_intervals.clear();
        state.manual_pause_seconds = 0.0;
        state.start_time = clock(start);
        state.end_time = clock(end);
        state.start_pending = false;
        state.start_candidate_at.clear();
        state.gross_seconds = (end_at - start_at).num_seconds() as f64;
        state.note = form.note.trim().into();
        state.last_timestamp = stamp(now);
        let mut pauses = Vec::new();
        for pause in &form.pauses {
            let from = form
                .day
                .and_time(time(&pause.start).ok_or("Ungültiger Pausenbeginn.")?);
            let to = form
                .day
                .and_time(time(&pause.end).ok_or("Ungültiges Pausenende.")?);
            if from < start_at || to > end_at || from >= to {
                return Err("Pausen müssen innerhalb der Arbeitszeit liegen.".into());
            }
            pauses.push((from, to, &pause.key));
        }
        pauses.sort_by_key(|(from, _, _)| *from);
        if pauses.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            return Err("Die Pausen überschneiden sich.".into());
        }
        for (from, to, key) in pauses {
            let label = self
                .settings
                .pause_windows
                .iter()
                .find(|window| &window.key == key)
                .map(|window| window.label.as_str())
                .unwrap_or("Manuell");
            state.add_pause(key, label, from, to);
        }
        if form.preserve_imported_total {
            let totals = state.pause_by_key();
            for (key, remainder) in &form.imported_remainders {
                let seconds = totals.get(key).copied().unwrap_or_default() + remainder;
                if key == "Manual" {
                    state.manual_pause_seconds = seconds as f64;
                } else {
                    state
                        .extra
                        .insert(format!("Pause{key}Seconds"), seconds.into());
                }
            }
        }
        if state.pause_total() as f64 > state.gross_seconds {
            return Err("Die Pausenzeit ist länger als die Bruttozeit.".into());
        }
        if form.day == now.date() {
            if state.manual_pause_active {
                state.manual_pause_started_at = stamp(now);
                state.manual_pause_counted_until = stamp(now);
            }
            self.store.save_session(&state)
        } else {
            self.store
                .write_days(&[&state], &self.settings, &self.store.entries()?)
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let paint = self.paint();
        egui::SidePanel::left("navigation")
            .exact_width(195.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(paint.sidebar)
                    .inner_margin(egui::Margin::symmetric(16, 18)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(35.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, 9.0, paint.inset);
                    painter.circle_stroke(rect.center(), 10.0, Stroke::new(1_f32, paint.accent));
                    painter.line_segment(
                        [rect.center() - Vec2::new(0.0, 6.0), rect.center()],
                        Stroke::new(1_f32, paint.accent),
                    );
                    painter.line_segment(
                        [rect.center(), rect.center() + Vec2::new(5.5, 0.0)],
                        Stroke::new(1_f32, paint.accent),
                    );
                    ui.label(RichText::new("Arbeitszeit").size(21.0).strong());
                });
                ui.add_space(24.0);
                for (page, label, icon) in [
                    (Page::Today, "Übersicht", 0),
                    (Page::History, "Historie", 1),
                    (Page::Projects, "Tätigkeiten", 2),
                    (Page::Todos, "Aufgaben", 4),
                    (Page::Settings, "Einstellungen", 3),
                ] {
                    let rect = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 39.0), Sense::click());
                    if rect.1.clicked() {
                        if page == Page::Settings && self.page != page {
                            self.draft = self.settings.clone();
                        }
                        self.page = page;
                        if page == Page::Todos {
                            self.todos.refresh(&self.store);
                        }
                        self.message = None;
                    }
                    let active = self.page == page;
                    if active || rect.1.hovered() {
                        ui.painter().rect_filled(rect.0, 8.0, paint.inset);
                    }
                    let color = if active { paint.accent } else { paint.muted };
                    let point = rect.0.left_center() + Vec2::new(17.0, 0.0);
                    nav_icon(ui.painter(), icon, point, color);
                    ui.painter().text(
                        point + Vec2::new(16.0, 0.0),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(15.0),
                        if active { paint.text } else { paint.muted },
                    );
                    rect.1.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
                    });
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    if ui.button("Datenordner öffnen").clicked() {
                        let result = platform::open_in_windows(self.store.path());
                        self.result(result, "Datenordner geöffnet");
                    }
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 3.5, paint.accent);
                        ui.label(paint.subdued("Lokale Daten"));
                    });
                });
            });
    }

    fn heading(&mut self, ui: &mut egui::Ui, title: &str, subtitle: &str, allow_add: bool) {
        let paint = self.paint();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(33.0).strong());
                ui.label(paint.subdued(subtitle));
            });
            if allow_add {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(paint.button("+ Tätigkeit")).clicked() {
                        self.start_activity(today());
                    }
                });
            }
        });
        ui.add_space(9.0);
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) {
        let paint = self.paint();
        let day = today();
        self.heading(
            ui,
            "Übersicht",
            &format!(
                "{} · {}",
                WEEKDAYS[day.weekday().num_days_from_monday() as usize],
                day.format("%d.%m.%Y")
            ),
            false,
        );
        let net = self.net_for(day);
        let (booked_today, remaining_to_book) =
            crate::model::daily_activity_balance(&self.entries, day, net);
        let target = self.settings.target();
        let remaining = (target - net).max(0);
        let pause_active = self.state.manual_pause_active;
        paint.panel().show(ui, |ui| {
            let width = ui.available_width();
            ui.set_min_width(width);
            ui.allocate_ui_with_layout(
                Vec2::new(width, 170.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let left_width = (width - 171.0).max(0.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_width, 166.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_min_width(left_width);
                            let (label, color) = if pause_active {
                                ("Manuelle Pause", paint.warning)
                            } else if self.state.start_pending {
                                ("Wartet auf Aktivität", paint.muted)
                            } else {
                                ("Erfassung läuft", paint.accent)
                            };
                            status_chip(ui, paint, label, color);
                            ui.add_space(3.0);
                            ui.label(paint.subdued("Nettoarbeitszeit"));
                            ui.label(RichText::new(duration(net)).size(49.0).monospace().strong());
                            ui.horizontal_wrapped(|ui| {
                                let action = if pause_active {
                                    "Pause beenden"
                                } else {
                                    "Pause starten"
                                };
                                if ui
                                    .add_enabled(!self.state.start_pending, paint.button(action))
                                    .clicked()
                                {
                                    self.toggle_pause();
                                }
                                if ui.button("Tag bearbeiten").clicked() {
                                    self.open_day(day);
                                }
                            });
                        },
                    );
                    ring(ui, paint, net as f32 / target.max(1) as f32);
                },
            );
        });
        ui.add_space(6.0);
        let start = if self.state.start_time.is_empty() {
            "–"
        } else {
            self.state
                .start_time
                .get(..5)
                .unwrap_or(&self.state.start_time)
        };
        let finish = if remaining == 0 {
            "Erreicht".into()
        } else if self.state.start_pending || pause_active {
            "–".into()
        } else {
            let goal = Local::now() + Duration::seconds(remaining);
            let suffix = if goal.date_naive() > day {
                " morgen"
            } else {
                ""
            };
            format!("{}{suffix}", goal.format("%H:%M"))
        };
        ui.columns(3, |columns| {
            metric(
                &mut columns[0],
                paint,
                "Arbeitsbeginn",
                start,
                "Erste erfasste Aktivität",
                paint.text,
            );
            metric(
                &mut columns[1],
                paint,
                "Pausenzeit",
                &duration(self.state.pause_total()),
                "Manuell und automatisch",
                paint.text,
            );
            metric(
                &mut columns[2],
                paint,
                "Voraussichtliches Ziel",
                &finish,
                &format!("Noch {}", duration(remaining)),
                paint.accent,
            );
        });
        ui.add_space(6.0);
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Tätigkeiten heute").size(23.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(paint.button("+ Tätigkeit")).clicked() {
                        self.start_activity(day);
                    }
                    if ui.link("Alle anzeigen").clicked() {
                        self.page = Page::Projects;
                    }
                });
            });
            ui.add_space(4.0);
            ui.columns(2, |columns| {
                for (column, label, seconds, color) in [
                    (0, "Heute gebucht", booked_today, paint.text),
                    (1, "Noch einzutragen", remaining_to_book, paint.accent),
                ] {
                    Frame::new()
                        .fill(paint.inset)
                        .corner_radius(10)
                        .inner_margin(12)
                        .show(&mut columns[column], |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(paint.subdued(label));
                            ui.label(
                                RichText::new(hours_text(seconds))
                                    .size(26.0)
                                    .strong()
                                    .color(color),
                            );
                        });
                }
            });
            ui.add_space(6.0);
            let items: Vec<_> = self
                .entries
                .iter()
                .rev()
                .filter(|entry| date(&entry.datum) == Some(day))
                .cloned()
                .collect();
            if items.is_empty() {
                ui.label(paint.subdued("Für heute sind noch keine Tätigkeiten erfasst."));
            }
            for entry in items {
                if activity_row(ui, paint, &entry, false) {
                    self.edit_activity(&entry);
                }
            }
        });
        ui.add_space(6.0);
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let week = week_start(day);
            let values: Vec<_> = (0..7)
                .map(|offset| self.net_for(week + Duration::days(offset)))
                .collect();
            ui.label(RichText::new("Diese Woche").size(19.0).strong());
            ui.label(paint.subdued(&format!(
                "{} / {} h",
                hours_text(values.iter().sum()),
                comma(self.settings.week_target_hours)
            )));
            week_chart(
                ui,
                paint,
                &values,
                day.weekday().num_days_from_monday() as usize,
                self.settings.week_target_hours / 5.0,
            );
        });
    }

    fn month_picker(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("‹").on_hover_text("Vorheriger Monat").clicked() {
                self.month = month_start(self.month - Duration::days(1));
            }
            ui.label(RichText::new(month_label(self.month)).strong());
            let current = month_start(today());
            if ui
                .add_enabled(self.month < current, egui::Button::new("›"))
                .on_hover_text("Nächster Monat")
                .clicked()
            {
                self.month = month_start(self.month + Duration::days(32));
            }
            if self.month != current && ui.small_button("Aktueller Monat").clicked() {
                self.month = current;
            }
        });
    }

    fn period(&self) -> (NaiveDate, NaiveDate) {
        let end = (month_start(self.month + Duration::days(32)) - Duration::days(1)).min(today());
        (self.month, end)
    }

    fn history_page(&mut self, ui: &mut egui::Ui) {
        let paint = self.paint();
        self.heading(
            ui,
            "Historie",
            "Arbeitszeiten prüfen, bearbeiten und exportieren",
            false,
        );
        ui.horizontal(|ui| {
            self.month_picker(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Monatsbericht öffnen").clicked() {
                    let (start, end) = self.period();
                    let result = self.export_report(start, end, &month_label(self.month));
                    self.result(result, "Monatsbericht geöffnet");
                }
                if ui.button("Wochenbericht").clicked() {
                    let end = today();
                    let result = self.export_report(week_start(end), end, "Diese Woche");
                    self.result(result, "Wochenbericht geöffnet");
                }
            });
        });
        let (start, end) = self.period();
        let total: i64 = (0..=(end - start).num_days())
            .map(|offset| self.net_for(start + Duration::days(offset)))
            .sum();
        let regular_days = (0..=(end - start).num_days())
            .filter(|offset| {
                (start + Duration::days(*offset))
                    .weekday()
                    .number_from_monday()
                    <= 5
            })
            .count();
        let expected =
            (regular_days as f64 * self.settings.week_target_hours / 5.0 * 3600.0).round() as i64;
        let month_entries = self
            .entries
            .iter()
            .filter(|entry| date(&entry.datum).is_some_and(|value| value >= start && value <= end))
            .count();
        ui.columns(3, |columns| {
            metric(
                &mut columns[0],
                paint,
                "Netto",
                &hours_text(total),
                "Erfasste Arbeitszeit",
                paint.text,
            );
            metric(
                &mut columns[1],
                paint,
                "Monatssaldo",
                &signed_hours(total - expected),
                &format!("Soll bis heute  {}", hours_text(expected)),
                paint.accent,
            );
            metric(
                &mut columns[2],
                paint,
                "Tätigkeiten",
                &month_entries.to_string(),
                "Gebuchte Aufgaben",
                paint.blue,
            );
        });
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Kalendertage").size(19.0).strong());
            if let Some(first) = self
                .history
                .keys()
                .copied()
                .find(|day| *day <= today() && self.workday_exists(*day))
            {
                let elapsed = (today() - first).num_days();
                let weekdays = (0..=elapsed)
                    .filter(|offset| {
                        (first + Duration::days(*offset))
                            .weekday()
                            .number_from_monday()
                            <= 5
                    })
                    .count();
                let net: i64 = (0..=elapsed)
                    .map(|offset| self.net_for(first + Duration::days(offset)))
                    .sum();
                let expected =
                    (weekdays as f64 * self.settings.week_target_hours * 720.0).round() as i64;
                ui.label(paint.subdued(&format!(
                    "Gesamtsaldo seit {}  ·  {}",
                    first.format("%d.%m.%Y"),
                    signed_hours(net - expected)
                )));
            }
            for offset in (0..=(end - start).num_days()).rev() {
                let day = start + Duration::days(offset);
                let exists = self.workday_exists(day);
                let activities = self
                    .entries
                    .iter()
                    .filter(|entry| date(&entry.datum) == Some(day))
                    .count();
                let duration = if exists {
                    duration(self.net_for(day))
                } else {
                    "–".into()
                };
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [105.0, 25.0],
                        egui::Label::new(
                            RichText::new(
                                day.format("%a  %d.%m.")
                                    .to_string()
                                    .replace("Mon", "Mo")
                                    .replace("Tue", "Di")
                                    .replace("Wed", "Mi")
                                    .replace("Thu", "Do")
                                    .replace("Fri", "Fr")
                                    .replace("Sat", "Sa")
                                    .replace("Sun", "So"),
                            )
                            .strong(),
                        ),
                    );
                    ui.label(RichText::new(duration).monospace());
                    if activities > 0 && !exists {
                        ui.label(RichText::new("Arbeitszeit fehlt").color(paint.warning));
                    } else if activities > 0 {
                        ui.label(paint.subdued(&format!("{activities} Tätigkeiten")));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .small_button(if exists { "Bearbeiten" } else { "Nachtragen" })
                            .clicked()
                        {
                            self.open_day(day);
                        }
                    });
                });
            }
        });
    }

    fn projects_page(&mut self, ui: &mut egui::Ui) {
        let paint = self.paint();
        self.heading(
            ui,
            "Tätigkeiten",
            "Projektzeiten suchen, erfassen und auswerten",
            true,
        );
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.only_month, "Monatsfilter");
            if self.only_month {
                self.month_picker(ui);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Tätigkeit oder Projekt suchen")
                        .desired_width(230.0),
                );
            });
        });
        let (from, to) = self.period();
        let search = self.search.trim().to_lowercase();
        let mut by_project: BTreeMap<String, f64> = BTreeMap::new();
        let mut items: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| {
                (!self.only_month || date(&entry.datum).is_some_and(|day| day >= from && day <= to))
                    && (search.is_empty()
                        || entry.projekt.to_lowercase().contains(&search)
                        || entry.beschreibung.to_lowercase().contains(&search))
            })
            .cloned()
            .collect();
        for entry in &items {
            *by_project.entry(entry.projekt.clone()).or_default() += entry.stunden;
        }
        let mut projects: Vec<_> = by_project.into_iter().collect();
        projects.sort_by(|first, second| second.1.total_cmp(&first.1).then(first.0.cmp(&second.0)));
        let count = items.len();
        let hours: f64 = items.iter().map(|entry| entry.stunden).sum();
        let total_hours: f64 = self.entries.iter().map(|entry| entry.stunden).sum();
        ui.columns(4, |columns| {
            metric(
                &mut columns[0],
                paint,
                "Gesamtstunden",
                &format!("{} h", comma(total_hours)),
                "Alle Tätigkeiten",
                paint.accent,
            );
            metric(
                &mut columns[1],
                paint,
                "Gebuchte Zeit",
                &format!("{} h", comma(hours)),
                "Passend zur Suche",
                paint.text,
            );
            metric(
                &mut columns[2],
                paint,
                "Tätigkeiten",
                &count.to_string(),
                "Passende Einträge",
                paint.text,
            );
            metric(
                &mut columns[3],
                paint,
                "Projekte",
                &projects.len().to_string(),
                "Nach Zeit sortiert",
                paint.blue,
            );
        });
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Projektverteilung").size(19.0).strong());
            if projects.is_empty() {
                ui.label(paint.subdued("Keine Einträge für diese Auswahl."));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(self.project.is_none(), "Alle Projekte")
                    .clicked()
                {
                    self.project = None;
                }
                for (project, time) in &projects {
                    let name = if project.is_empty() {
                        "Ohne Projekt"
                    } else {
                        project
                    };
                    if ui
                        .selectable_label(
                            self.project.as_ref() == Some(project),
                            format!("{name}  ·  {} h", comma(*time)),
                        )
                        .clicked()
                    {
                        self.project = if self.project.as_ref() == Some(project) {
                            None
                        } else {
                            Some(project.clone())
                        };
                    }
                }
            });
        });
        if let Some(project) = &self.project {
            items.retain(|entry| &entry.projekt == project);
        }
        items.sort_by(|a, b| {
            date(&b.datum)
                .cmp(&date(&a.datum))
                .then(b.erfasst_am.cmp(&a.erfasst_am))
        });
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Einträge").size(19.0).strong());
            if items.is_empty() {
                ui.label(paint.subdued("Keine Tätigkeiten gefunden."));
            }
            for entry in items {
                if activity_row(ui, paint, &entry, true) {
                    self.edit_activity(&entry);
                }
            }
        });
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let paint = self.paint();
        self.heading(
            ui,
            "Einstellungen",
            "Arbeitsziele, Erfassung und Darstellung",
            false,
        );
        ui.columns(2, |columns| {
            paint.panel().show(&mut columns[0], |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Arbeitsziele").size(19.0).strong());
                setting_number(
                    ui,
                    "Tagesziel",
                    &mut self.draft.target_net_hours,
                    0.5..=24.0,
                    " h",
                );
                setting_number(
                    ui,
                    "Wochenziel",
                    &mut self.draft.week_target_hours,
                    1.0..=100.0,
                    " h",
                );
                ui.checkbox(
                    &mut self.draft.notify_target_reached,
                    "Beim Tagesziel benachrichtigen",
                );
            });
            paint.panel().show(&mut columns[1], |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Automatische Erfassung").size(19.0).strong());
                setting_number(
                    ui,
                    "Messintervall",
                    &mut self.draft.interval_seconds,
                    1..=60,
                    " s",
                );
                setting_number(
                    ui,
                    "Inaktivitätsschwelle",
                    &mut self.draft.idle_threshold_seconds,
                    1..=600,
                    " s",
                );
                setting_number(
                    ui,
                    "Start-Offset",
                    &mut self.draft.start_offset_minutes,
                    0..=240,
                    " min",
                );
            });
        });
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Pausenfenster").size(19.0).strong());
            let mut remove = None;
            for (index, window) in self.draft.pause_windows.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut window.enabled, "");
                        ui.add(
                            egui::TextEdit::singleline(&mut window.label)
                                .hint_text("Name")
                                .desired_width(130.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut window.start)
                                .hint_text("Von")
                                .desired_width(63.0),
                        );
                        ui.label("bis");
                        ui.add(
                            egui::TextEdit::singleline(&mut window.end)
                                .hint_text("Bis")
                                .desired_width(63.0),
                        );
                        if !["Morning", "Noon"].contains(&window.key.as_str())
                            && ui.small_button("Entfernen").clicked()
                        {
                            remove = Some(index);
                        }
                    });
                });
            }
            if let Some(index) = remove {
                self.draft.pause_windows.remove(index);
            }
            if ui.button("+ Pausenfenster").clicked() {
                let key = format!("Extra{}", uuid::Uuid::new_v4().simple());
                self.draft
                    .pause_windows
                    .push(PauseWindow::new(&key, "", "15:00", "15:15"));
            }
        });
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Darstellung und Start").size(19.0).strong());
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.draft.theme, "Dark".into(), "Dunkel");
                ui.selectable_value(&mut self.draft.theme, "Light".into(), "Hell");
            });
            ui.checkbox(
                &mut self.draft.always_on_top,
                "Fenster im Vordergrund halten",
            );
            let mut autostart = self.autostart;
            if ui
                .checkbox(&mut autostart, "Arbeitszeit bei Windows-Anmeldung starten")
                .changed()
            {
                let result = platform::set_autostart(self.store.path(), autostart, self.installed);
                if result.is_ok() {
                    self.autostart = autostart;
                }
                self.result(result, "Autostart aktualisiert");
            }
            ui.label(paint.subdued(&platform::display_path(self.store.path())));
        });
        if ui.add(paint.button("Einstellungen speichern")).clicked() {
            let result = (|| -> Result<()> {
                let mut active_windows = Vec::new();
                for window in &self.draft.pause_windows {
                    let (Some(start), Some(end)) = (time(&window.start), time(&window.end)) else {
                        return Err("Pausenfenster benötigen Uhrzeiten im Format HH:MM.".into());
                    };
                    if start >= end || window.label.trim().is_empty() {
                        return Err(
                            "Ein Pausenfenster benötigt einen Namen und ein Ende nach dem Beginn."
                                .into(),
                        );
                    }
                    if window.enabled {
                        active_windows.push((start, end));
                    }
                }
                active_windows.sort_unstable();
                if active_windows.windows(2).any(|pair| pair[0].1 > pair[1].0) {
                    return Err("Aktive Pausenfenster dürfen sich nicht überschneiden.".into());
                }
                let _guard = platform::data_lock()?;
                self.draft.normalize();
                self.store.save_preferences(&self.draft)
            })();
            if result.is_ok() {
                self.settings = self.draft.clone();
                self.style(ui.ctx());
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                        if self.settings.always_on_top {
                            egui::WindowLevel::AlwaysOnTop
                        } else {
                            egui::WindowLevel::Normal
                        },
                    ));
            }
            self.result(result, "Einstellungen gespeichert");
        }
    }

    fn activity_dialog(&mut self, ctx: &egui::Context) {
        if !self.activity_editor {
            return;
        }
        let paint = self.paint();
        let warning = self
            .message
            .as_ref()
            .and_then(|(text, error)| (*error).then_some(text.as_str()));
        let (mut visible, action) = self.activity.show(ctx, paint, warning);
        if let Some(delete) = action {
            let result = self.save_activity(delete);
            visible = result.is_err();
            self.result(
                result,
                if delete {
                    "Tätigkeit gelöscht"
                } else {
                    "Tätigkeit gespeichert"
                },
            );
        }
        self.activity_editor = visible;
    }

    fn day_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.day_editor.take() else {
            return;
        };
        let paint = self.paint();
        let mut visible = true;
        let mut save = false;
        egui::Window::new(format!("Arbeitszeit am {}", form.day.format("%d.%m.%Y")))
            .open(&mut visible)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Beginn");
                            ui.add(
                                egui::TextEdit::singleline(&mut form.start)
                                    .hint_text("08:00")
                                    .desired_width(100.0),
                            );
                            ui.label("Ende");
                            ui.add(
                                egui::TextEdit::singleline(&mut form.end)
                                    .hint_text("16:30")
                                    .desired_width(100.0),
                            );
                        });
                        ui.label("Notiz");
                        ui.add(
                            egui::TextEdit::multiline(&mut form.note)
                                .desired_rows(2)
                                .desired_width(420.0),
                        );
                        ui.separator();
                        ui.label(RichText::new("Pausen").strong());
                        let mut remove = None;
                        for (index, pause) in form.pauses.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                let label = self
                                    .settings
                                    .pause_windows
                                    .iter()
                                    .find(|window| window.key == pause.key)
                                    .map(|window| window.label.as_str())
                                    .unwrap_or("Manuell");
                                egui::ComboBox::from_id_salt(("pause_key", index))
                                    .selected_text(label)
                                    .width(106.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut pause.key,
                                            "Manual".into(),
                                            "Manuell",
                                        );
                                        for window in &self.settings.pause_windows {
                                            ui.selectable_value(
                                                &mut pause.key,
                                                window.key.clone(),
                                                &window.label,
                                            );
                                        }
                                    });
                                ui.add(
                                    egui::TextEdit::singleline(&mut pause.start)
                                        .hint_text("Von")
                                        .desired_width(76.0),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut pause.end)
                                        .hint_text("Bis")
                                        .desired_width(76.0),
                                );
                                if ui.small_button("Entfernen").clicked() {
                                    remove = Some(index);
                                }
                            });
                        }
                        if let Some(index) = remove {
                            form.pauses.remove(index);
                        }
                        if ui.small_button("+ Pause").clicked() {
                            form.pauses.push(PauseForm {
                                key: "Manual".into(),
                                start: String::new(),
                                end: String::new(),
                            });
                        }
                        if !form.imported_remainders.is_empty() {
                            ui.checkbox(
                                &mut form.preserve_imported_total,
                                "Importierte Pausensumme ohne Uhrzeiten behalten",
                            );
                        }
                        if form.review_pauses {
                            ui.label(RichText::new("Historische Pausenzeiten prüfen. Beim Speichern wird die Nettozeit aus den bestätigten Zeiten berechnet.").color(paint.warning));
                        }
                        if !form.error.is_empty() {
                            ui.label(RichText::new(&form.error).color(paint.warning));
                        }
                    });
                ui.add_space(7.0);
                save = ui.add(paint.button("Tag speichern")).clicked();
            });
        if save {
            match self.save_day(&form) {
                Ok(()) => {
                    self.result(Ok(()), "Arbeitstag gespeichert");
                    visible = false;
                }
                Err(error) => form.error = error.to_string(),
            }
        }
        if visible {
            self.day_editor = Some(form);
        }
    }

    fn export_report(&self, start: NaiveDate, end: NaiveDate, title: &str) -> Result<()> {
        use std::io::Write as _;
        let reports = self.store.path().join("reports");
        fs::create_dir_all(&reports)?;
        let path = reports.join(format!("Arbeitszeit-{start}-{end}.html"));
        let html = crate::report::render(
            start,
            end,
            title,
            self.settings.week_target_hours,
            &self.history,
            &self.state,
            &self.entries,
        )?;
        atomic_write(&path, |file| Ok(file.write_all(html.as_bytes())?))?;
        platform::open_in_windows(&path)
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let paint = self.paint();
        let tray_actions: Vec<_> = self
            .tray_actions
            .as_ref()
            .into_iter()
            .flat_map(|receiver| receiver.try_iter())
            .collect();
        for action in tray_actions {
            match action {
                TrayAction::Open | TrayAction::OpenTodos => {
                    if matches!(action, TrayAction::OpenTodos) {
                        self.page = Page::Todos;
                        self.todos.refresh(&self.store);
                    }
                    self.shown = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::Quit => {
                    self.exiting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                TrayAction::StopTracking => {
                    if let Err(error) =
                        atomic_write(&self.store.path().join("rust-tracker.stop"), |_| Ok(()))
                    {
                        self.message = Some((error.to_string(), true));
                        self.shown = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    } else {
                        self.exiting = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
        if !self.exiting
            && self.tray.is_some()
            && ctx.input(|input| input.viewport().close_requested())
        {
            self.shown = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        let refresh_interval = std::time::Duration::from_secs(if self.shown { 1 } else { 5 });
        if self.last_refresh.elapsed() >= refresh_interval {
            self.refresh();
            if self.page == Page::Todos {
                self.todos.refresh(&self.store);
            }
        }
        if self.settings.notify_target_reached
            && self
                .state
                .extra
                .get("RustTargetReached")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
            && self.state.date != self.target_notice
        {
            self.target_notice = self.state.date.clone();
            self.message = Some(("Tagesziel erreicht".into(), false));
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        ctx.request_repaint_after(refresh_interval);
        self.sidebar(ctx);
        CentralPanel::show(self, ctx, paint);

        self.activity_dialog(ctx);
        self.todos.dialog(ctx, paint, &self.store);
        self.day_dialog(ctx);
        if let Some(path) = &self.snapshot {
            if self.snapshot_frame < 4 {
                self.snapshot_frame += 1;
                if self.snapshot_frame == 4 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                        egui::UserData::default(),
                    ));
                }
                ctx.request_repaint();
            } else if let Some(image) = ctx.input(|input| {
                input.events.iter().find_map(|event| {
                    if let egui::Event::Screenshot { image, .. } = event {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            }) {
                let bytes: Vec<_> = image
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect();
                if let Err(error) = image::save_buffer(
                    path,
                    &bytes,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    eprintln!("{error}");
                }
                self.exiting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

struct CentralPanel;

impl CentralPanel {
    fn show(app: &mut App, ctx: &egui::Context, paint: Paint) {
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(paint.background)
                    .inner_margin(egui::Margin::symmetric(23, 16)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(match app.page {
                        Page::Today => "overview",
                        Page::History => "history",
                        Page::Projects => "projects",
                        Page::Todos => "todos",
                        Page::Settings => "settings",
                    })
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if !app.health.is_empty() {
                            let error = format!("Speichern: {}", app.health);
                            status_chip(ui, paint, &error, paint.warning);
                        }
                        if let Some((message, error)) = &app.message {
                            let message = message.clone();
                            let color = if *error { paint.warning } else { paint.accent };
                            ui.horizontal(|ui| {
                                status_chip(ui, paint, &message, color);
                                if ui
                                    .small_button("×")
                                    .on_hover_text("Meldung schließen")
                                    .clicked()
                                {
                                    app.message = None;
                                }
                            });
                        }
                        match app.page {
                            Page::Today => app.dashboard(ui),
                            Page::History => app.history_page(ui),
                            Page::Projects => app.projects_page(ui),
                            Page::Todos => {
                                app.heading(
                                    ui,
                                    "Aufgaben",
                                    "To-dos für Projekte und Aufgabenlisten",
                                    false,
                                );
                                app.todos.show(ui, paint, &app.store);
                            }
                            Page::Settings => app.settings_page(ui),
                        }
                    });
            });
    }
}

fn nav_icon(painter: &egui::Painter, icon: u8, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1_f32, color);
    match icon {
        0 => {
            for (x, y) in [(-3.5, -3.5), (3.5, -3.5), (-3.5, 3.5), (3.5, 3.5)] {
                painter.rect_stroke(
                    Rect::from_center_size(center + Vec2::new(x, y), Vec2::splat(5.0)),
                    1.0,
                    stroke,
                    StrokeKind::Inside,
                );
            }
        }
        1 => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(13.0, 12.0)),
                2.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    center + Vec2::new(-6.0, -2.0),
                    center + Vec2::new(6.0, -2.0),
                ],
                stroke,
            );
        }
        2 => {
            for offset in [-4.0, 0.0, 4.0] {
                painter.line_segment(
                    [
                        center + Vec2::new(-6.0, offset),
                        center + Vec2::new(6.0, offset),
                    ],
                    stroke,
                );
            }
        }
        4 => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::splat(11.0)),
                2.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment(
                [center + Vec2::new(-3.0, 0.0), center + Vec2::new(-0.5, 2.0)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(-0.5, 2.0), center + Vec2::new(3.0, -2.0)],
                stroke,
            );
        }
        _ => {
            painter.circle_stroke(center, 6.0, stroke);
            painter.circle_filled(center, 2.0, color);
        }
    }
}

fn status_chip(ui: &mut egui::Ui, paint: Paint, label: &str, color: Color32) {
    Frame::new()
        .fill(paint.inset)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(9, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, color);
                ui.label(RichText::new(label).color(color).size(12.0).strong());
            });
        });
}

fn ring(ui: &mut egui::Ui, paint: Paint, value: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(142.0, 145.0), Sense::hover());
    let center = rect.center();
    let radius = 52.0;
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(8.0_f32, paint.inset));
    let progress = value.clamp(0.0, 1.0);
    if progress > 0.0 {
        let points = (0..=96)
            .map(|point| {
                let angle = -std::f32::consts::FRAC_PI_2
                    + std::f32::consts::TAU * progress * point as f32 / 96.0;
                center + Vec2::angled(angle) * radius
            })
            .collect();
        ui.painter().add(egui::Shape::line(
            points,
            Stroke::new(8.0_f32, paint.accent),
        ));
    }
    ui.painter().text(
        center - Vec2::new(0.0, 7.0),
        Align2::CENTER_CENTER,
        format!("{}%", (value * 100.0).round() as i64),
        FontId::proportional(27.0),
        paint.text,
    );
    ui.painter().text(
        center + Vec2::new(0.0, 17.0),
        Align2::CENTER_CENTER,
        "vom Tagesziel",
        FontId::proportional(11.0),
        paint.muted,
    );
}

fn metric(ui: &mut egui::Ui, paint: Paint, label: &str, value: &str, detail: &str, color: Color32) {
    paint.panel().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(paint.subdued(label));
        ui.label(RichText::new(value).size(25.0).strong().color(color));
        ui.label(paint.subdued(detail).size(12.0));
    });
}

fn week_chart(ui: &mut egui::Ui, paint: Paint, values: &[i64], current: usize, target: f64) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 123.0), Sense::hover());
    let painter = ui.painter();
    let bottom = rect.bottom() - 24.0;
    let plot_height = rect.height() - 32.0;
    let width = rect.width() / 7.0;
    let target_seconds = (target * 3600.0) as i64;
    let top = values
        .iter()
        .copied()
        .max()
        .unwrap_or_default()
        .max(target_seconds)
        .max(1) as f32
        * 1.08;
    let goal_line = bottom - target_seconds as f32 / top * plot_height;
    painter.hline(rect.x_range(), goal_line, Stroke::new(1_f32, paint.line));
    for (index, (value, weekday)) in values.iter().zip(WEEKDAYS).enumerate() {
        let x = rect.left() + width * (index as f32 + 0.5);
        let height = (value.max(&0).to_owned() as f32 / top * plot_height).max(3.0);
        let half = (width * 0.23).min(14.0);
        let bar = Rect::from_min_max(
            Pos2::new(x - half, bottom - height),
            Pos2::new(x + half, bottom),
        );
        let color = if index == current {
            paint.accent
        } else if *value > 0 {
            paint.blue
        } else {
            paint.line
        };
        painter.rect_filled(bar, 5.0, color);
        painter.text(
            Pos2::new(x, rect.bottom() - 9.0),
            Align2::CENTER_CENTER,
            weekday,
            FontId::proportional(12.0),
            if index == current {
                paint.accent
            } else {
                paint.muted
            },
        );
        let zone = Rect::from_min_max(
            Pos2::new(x - width / 2.0, rect.top()),
            Pos2::new(x + width / 2.0, rect.bottom()),
        );
        ui.interact(zone, ui.id().with(("week", index)), Sense::hover())
            .on_hover_text(hours_text(*value));
    }
}

fn activity_row(ui: &mut egui::Ui, paint: Paint, entry: &Entry, show_date: bool) -> bool {
    let mut edit = false;
    ui.separator();
    ui.horizontal(|ui| {
        let size = (ui.available_width() - 148.0).max(60.0);
        ui.allocate_ui_with_layout(Vec2::new(size, 37.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(size);
            ui.add(egui::Label::new(RichText::new(&entry.beschreibung).strong()).wrap());
            let mut context = if entry.projekt.is_empty() {
                "Ohne Projekt".into()
            } else {
                entry.projekt.clone()
            };
            if show_date && let Some(day) = date(&entry.datum) {
                context = format!("{} · {context}", day.format("%d.%m.%Y"));
            }
            ui.add(egui::Label::new(paint.subdued(&context).size(12.0)).truncate());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            edit = ui
                .small_button("Bearbeiten")
                .on_hover_text("Tätigkeit bearbeiten")
                .clicked();
            ui.label(RichText::new(format!("{} h", comma(entry.stunden))).color(paint.accent));
        });
    });
    edit
}

fn setting_number<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    unit: &str,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::DragValue::new(value).range(range).suffix(unit));
        });
    });
}
mod todos;
