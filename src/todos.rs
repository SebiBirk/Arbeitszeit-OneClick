use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListKind {
    #[default]
    Project,
    TaskList,
}

impl ListKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "Projekt",
            Self::TaskList => "Aufgabenliste",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TodoList {
    pub id: Uuid,
    pub name: String,
    pub kind: ListKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Todo {
    pub id: Uuid,
    pub list: Uuid,
    pub title: String,
    pub due: Option<NaiveDateTime>,
    pub remind: bool,
    pub done: bool,
    pub reminded: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Todos {
    pub lists: Vec<TodoList>,
    pub items: Vec<Todo>,
}

impl Todos {
    pub fn project_names(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .lists
            .iter()
            .filter(|list| list.kind == ListKind::Project)
            .map(|list| list.name.clone())
            .collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        names
    }

    pub fn edit_list(
        &mut self,
        id: Option<Uuid>,
        name: &str,
        kind: ListKind,
    ) -> crate::store::Result<Uuid> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Bitte einen Namen eingeben.".into());
        }
        if self.lists.iter().any(|list| {
            Some(list.id) != id
                && list.kind == kind
                && list.name.to_lowercase() == name.to_lowercase()
        }) {
            return Err("Eine Liste dieses Typs mit diesem Namen existiert bereits.".into());
        }
        if let Some(id) = id {
            let list = self
                .lists
                .iter_mut()
                .find(|list| list.id == id)
                .ok_or("Die Liste wurde inzwischen gelöscht.")?;
            list.name = name.to_owned();
            list.kind = kind;
            Ok(id)
        } else {
            let id = Uuid::new_v4();
            self.lists.push(TodoList {
                id,
                name: name.to_owned(),
                kind,
            });
            Ok(id)
        }
    }

    pub fn remove_list(&mut self, id: Uuid) -> crate::store::Result<()> {
        if self.items.iter().any(|todo| todo.list == id) {
            return Err("Verschiebe oder lösche zuerst die To-dos dieser Liste.".into());
        }
        self.lists.retain(|list| list.id != id);
        Ok(())
    }

    pub fn edit_todo(
        &mut self,
        id: Option<Uuid>,
        list: Uuid,
        title: &str,
        due: Option<NaiveDateTime>,
        remind: bool,
    ) -> crate::store::Result<()> {
        let title = title.trim();
        if title.is_empty() {
            return Err("Bitte einen Titel eingeben.".into());
        }
        if remind && due.is_none() {
            return Err("Für eine Erinnerung bitte Datum und Uhrzeit festlegen.".into());
        }
        if !self.lists.iter().any(|candidate| candidate.id == list) {
            return Err("Bitte ein Projekt oder eine Aufgabenliste wählen.".into());
        }
        if let Some(id) = id {
            let todo = self
                .items
                .iter_mut()
                .find(|todo| todo.id == id)
                .ok_or("Das To-do wurde inzwischen gelöscht.")?;
            if todo.due != due || todo.remind != remind {
                todo.reminded = false;
            }
            todo.list = list;
            todo.title = title.to_owned();
            todo.due = due;
            todo.remind = remind;
        } else {
            self.items.push(Todo {
                id: Uuid::new_v4(),
                list,
                title: title.to_owned(),
                due,
                remind,
                done: false,
                reminded: false,
            });
        }
        Ok(())
    }

    pub fn due_reminders(&self, now: NaiveDateTime) -> Vec<&Todo> {
        let mut due: Vec<_> = self
            .items
            .iter()
            .filter(|todo| {
                !todo.done
                    && todo.remind
                    && !todo.reminded
                    && todo.due.is_some_and(|date| date <= now)
            })
            .collect();
        due.sort_by_key(|todo| todo.due);
        due
    }
}
