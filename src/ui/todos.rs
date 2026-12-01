use super::{Paint, Result, RichText, Store, egui, platform};
use crate::{
    model::{date, time},
    todos::{ListKind, Todo, Todos},
};
use chrono::{Local, NaiveDateTime};
use uuid::Uuid;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    Open,
    Done,
    All,
}

enum Editor {
    List {
        id: Option<Uuid>,
        name: String,
        kind: ListKind,
    },
    Task {
        id: Option<Uuid>,
        list: Uuid,
        title: String,
        day: String,
        clock: String,
        remind: bool,
    },
}

#[derive(Default)]
pub(super) struct TodoPanel {
    data: Todos,
    selected: Option<Uuid>,
    filter: Filter,
    editor: Option<Editor>,
    confirm_delete: bool,
    error: Option<String>,
}

impl TodoPanel {
    pub(super) fn refresh(&mut self, store: &Store) {
        match store.todos() {
            Ok(data) => {
                self.data = data;
                if self
                    .selected
                    .is_none_or(|id| !self.data.lists.iter().any(|list| list.id == id))
                {
                    self.selected = self.data.lists.first().map(|list| list.id);
                }
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn change(
        &mut self,
        store: &Store,
        action: impl FnOnce(&mut Todos) -> Result<Option<Uuid>>,
    ) -> bool {
        let result = (|| {
            let _guard = platform::data_lock()?;
            let mut data = store.todos()?;
            let selection = action(&mut data)?;
            store.save_todos(&data)?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((data, selection))
        })();
        match result {
            Ok((data, selection)) => {
                self.data = data;
                self.error = None;
                if let Some(id) = selection {
                    self.selected = Some(id);
                } else if self
                    .selected
                    .is_some_and(|id| !self.data.lists.iter().any(|list| list.id == id))
                {
                    self.selected = self.data.lists.first().map(|list| list.id);
                }
                true
            }
            Err(error) => {
                self.error = Some(error.to_string());
                false
            }
        }
    }

    fn open_editor(&mut self, editor: Editor) {
        self.error = None;
        self.confirm_delete = false;
        self.editor = Some(editor);
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, paint: Paint, store: &Store) {
        if self.editor.is_none() {
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(paint.warning));
            }
        }
        if ui.available_width() >= 710.0 {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(235.0, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_width(235.0);
                        self.lists(ui, paint);
                    },
                );
                self.items(ui, paint, store);
            });
        } else {
            self.lists(ui, paint);
            self.items(ui, paint, store);
        }
    }

    fn lists(&mut self, ui: &mut egui::Ui, paint: Paint) {
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Listen").size(19.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("+ Neu").clicked() {
                        self.open_editor(Editor::List {
                            id: None,
                            name: String::new(),
                            kind: ListKind::Project,
                        });
                    }
                });
            });
            if self.data.lists.is_empty() {
                ui.label(paint.subdued("Noch keine Listen."));
            }
            for kind in [ListKind::Project, ListKind::TaskList] {
                if !self.data.lists.iter().any(|list| list.kind == kind) {
                    continue;
                }
                ui.label(
                    paint
                        .subdued(if kind == ListKind::Project {
                            "Projekte"
                        } else {
                            "Aufgabenlisten"
                        })
                        .size(12.0)
                        .strong(),
                );
                for list in self.data.lists.iter().filter(|list| list.kind == kind) {
                    let open = self
                        .data
                        .items
                        .iter()
                        .filter(|todo| todo.list == list.id && !todo.done)
                        .count();
                    let label = format!("{} · {open}", list.name);
                    if ui
                        .selectable_label(self.selected == Some(list.id), label)
                        .clicked()
                    {
                        self.selected = Some(list.id);
                        self.filter = Filter::Open;
                    }
                }
            }
        });
    }

    fn items(&mut self, ui: &mut egui::Ui, paint: Paint, store: &Store) {
        let Some(list) = self
            .data
            .lists
            .iter()
            .find(|list| Some(list.id) == self.selected)
            .cloned()
        else {
            paint.panel().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(paint.subdued(
                    "Lege ein Projekt oder eine Aufgabenliste an, um To-dos zu erfassen.",
                ));
            });
            return;
        };
        let mut items: Vec<_> = self
            .data
            .items
            .iter()
            .filter(|todo| {
                todo.list == list.id
                    && match self.filter {
                        Filter::Open => !todo.done,
                        Filter::Done => todo.done,
                        Filter::All => true,
                    }
            })
            .cloned()
            .collect();
        items.sort_by_key(|todo| (todo.done, todo.due.is_none(), todo.due));
        paint.panel().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(paint.subdued(list.kind.label()));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&list.name).size(23.0).strong());
                if ui.small_button("Liste bearbeiten").clicked() {
                    self.open_editor(Editor::List {
                        id: Some(list.id),
                        name: list.name.clone(),
                        kind: list.kind,
                    });
                }
                if ui.add(paint.button("+ To-do")).clicked() {
                    self.open_editor(Editor::Task {
                        id: None,
                        list: list.id,
                        title: String::new(),
                        day: String::new(),
                        clock: "09:00".into(),
                        remind: false,
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.filter, Filter::Open, "Offen");
                ui.selectable_value(&mut self.filter, Filter::Done, "Erledigt");
                ui.selectable_value(&mut self.filter, Filter::All, "Alle");
            });
            if items.is_empty() {
                ui.label(paint.subdued("Keine To-dos in dieser Ansicht."));
            }
            let now = Local::now().naive_local();
            for todo in items {
                self.item_row(ui, paint, store, todo, now);
            }
        });
    }

    fn item_row(
        &mut self,
        ui: &mut egui::Ui,
        paint: Paint,
        store: &Store,
        todo: Todo,
        now: NaiveDateTime,
    ) {
        ui.separator();
        ui.push_id(todo.id, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut done = todo.done;
                let text = if done {
                    RichText::new(&todo.title).strikethrough()
                } else {
                    RichText::new(&todo.title).strong()
                };
                if ui.checkbox(&mut done, text).changed() {
                    self.change(store, |data| {
                        let item = data
                            .items
                            .iter_mut()
                            .find(|item| item.id == todo.id)
                            .ok_or("Das To-do wurde inzwischen gelöscht.")?;
                        item.done = done;
                        Ok(None)
                    });
                }
                if ui.small_button("Bearbeiten").clicked() {
                    self.open_editor(Editor::Task {
                        id: Some(todo.id),
                        list: todo.list,
                        title: todo.title.clone(),
                        day: todo
                            .due
                            .map(|date| date.format("%d.%m.%Y").to_string())
                            .unwrap_or_default(),
                        clock: todo
                            .due
                            .map(|date| date.format("%H:%M").to_string())
                            .unwrap_or_else(|| "09:00".into()),
                        remind: todo.remind,
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                if let Some(due) = todo.due {
                    let overdue = !todo.done && due < now;
                    let label = format!(
                        "{}{}",
                        if overdue {
                            "Überfällig · "
                        } else {
                            "Fällig · "
                        },
                        due.format("%d.%m.%Y, %H:%M")
                    );
                    ui.label(RichText::new(label).size(12.0).color(if overdue {
                        paint.warning
                    } else {
                        paint.muted
                    }));
                }
                if todo.remind {
                    ui.label(
                        paint
                            .subdued(if todo.reminded {
                                "Erinnert"
                            } else {
                                "Erinnerung aktiv"
                            })
                            .size(12.0),
                    );
                }
            });
        });
    }

    pub(super) fn dialog(&mut self, ctx: &egui::Context, paint: Paint, store: &Store) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        let (heading, exists) = match &editor {
            Editor::List { id, .. } => (
                if id.is_some() {
                    "Liste bearbeiten"
                } else {
                    "Neue Liste"
                },
                id.is_some(),
            ),
            Editor::Task { id, .. } => (
                if id.is_some() {
                    "To-do bearbeiten"
                } else {
                    "Neues To-do"
                },
                id.is_some(),
            ),
        };
        let mut visible = true;
        let mut save = false;
        let mut delete = false;
        egui::Window::new(heading)
            .open(&mut visible)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                match &mut editor {
                    Editor::List { name, kind, .. } => {
                        ui.label("Name");
                        ui.add(egui::TextEdit::singleline(name).desired_width(380.0));
                        ui.horizontal(|ui| {
                            ui.selectable_value(kind, ListKind::Project, "Projekt");
                            ui.selectable_value(kind, ListKind::TaskList, "Aufgabenliste");
                        });
                    }
                    Editor::Task {
                        list,
                        title,
                        day,
                        clock,
                        remind,
                        ..
                    } => {
                        ui.label("Titel");
                        ui.add(egui::TextEdit::singleline(title).desired_width(380.0));
                        let name = self
                            .data
                            .lists
                            .iter()
                            .find(|item| item.id == *list)
                            .map(|item| item.name.as_str())
                            .unwrap_or("Liste wählen");
                        egui::ComboBox::from_id_salt("todo-list-choice")
                            .selected_text(name)
                            .show_ui(ui, |ui| {
                                for item in &self.data.lists {
                                    ui.selectable_value(
                                        list,
                                        item.id,
                                        format!("{} · {}", item.kind.label(), item.name),
                                    );
                                }
                            });
                        ui.label("Fälligkeit (optional)");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(day)
                                    .hint_text("TT.MM.JJJJ")
                                    .desired_width(122.0),
                            );
                            ui.add(
                                egui::TextEdit::singleline(clock)
                                    .hint_text("HH:MM")
                                    .desired_width(65.0),
                            );
                            if ui.small_button("Heute").clicked() {
                                *day = Local::now().date_naive().format("%d.%m.%Y").to_string();
                            }
                        });
                        ui.checkbox(remind, "Bei Fälligkeit unter Windows erinnern");
                    }
                }
                if let Some(error) = &self.error {
                    ui.label(RichText::new(error).color(paint.warning));
                }
                ui.horizontal(|ui| {
                    save = ui.add(paint.button("Speichern")).clicked();
                    if exists {
                        if self.confirm_delete {
                            delete = ui
                                .button(RichText::new("Löschen bestätigen").color(paint.warning))
                                .clicked();
                        } else if ui.button("Löschen").clicked() {
                            self.confirm_delete = true;
                        }
                    }
                });
            });
        if save || delete {
            visible = !self.change(store, |data| match &editor {
                Editor::List { id, name, kind } => {
                    if let Some(id) = id.filter(|_| delete) {
                        data.remove_list(id)?;
                        Ok(None)
                    } else {
                        data.edit_list(*id, name, *kind).map(Some)
                    }
                }
                Editor::Task {
                    id,
                    list,
                    title,
                    day,
                    clock,
                    remind,
                } => {
                    if let Some(id) = id.filter(|_| delete) {
                        data.items.retain(|todo| todo.id != id);
                    } else {
                        let due = if day.trim().is_empty() {
                            None
                        } else {
                            Some(
                                date(day)
                                    .ok_or("Das Datum muss im Format TT.MM.JJJJ vorliegen.")?
                                    .and_time(
                                        time(clock)
                                            .ok_or("Die Uhrzeit muss im Format HH:MM vorliegen.")?,
                                    ),
                            )
                        };
                        data.edit_todo(*id, *list, title, due, *remind)?;
                    }
                    Ok(None)
                }
            });
        }
        if visible {
            self.editor = Some(editor);
        }
    }
}
