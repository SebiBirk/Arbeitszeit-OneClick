use crate::{
    paths, platform,
    store::{self, Store},
};
use std::io::{self, Read};

const LIMIT: usize = 128 * 1024;
const CURRENT: &str = "arbeitszeit-events.jsonl";
const PREVIOUS: &str = "arbeitszeit-events.previous.jsonl";

pub fn record(store: &Store, component: &'static str, event: &'static str) {
    let write = || -> store::Result<()> {
        let Some(_lock) = platform::Mutex::acquire(store.path(), "Ereignisse", 1000)? else {
            return Ok(());
        };
        let current = store.path().join(CURRENT);
        let event = serde_json::json!({
            "timestamp_utc": chrono::Utc::now().to_rfc3339(),
            "version": env!("CARGO_PKG_VERSION"),
            "component": component,
            "event": event,
        });
        let line = serde_json::to_string(&event)? + "\n";
        let mut bytes = Vec::new();
        match paths::open(&current) {
            Ok(file) => {
                file.take((LIMIT + 1) as u64).read_to_end(&mut bytes)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        if bytes.len() + line.len() > LIMIT {
            if bytes.len() <= LIMIT {
                store::write_if_changed(&store.path().join(PREVIOUS), &bytes)?;
            }
            bytes.clear();
        }
        bytes.extend_from_slice(line.as_bytes());
        store::write_if_changed(&current, &bytes)?;
        Ok(())
    };
    if write().is_err() {
        eprintln!("Arbeitszeit: Ereignisprotokoll konnte nicht geschrieben werden.");
    }
}

pub struct Lifecycle<'a> {
    store: &'a Store,
    component: &'static str,
}

impl<'a> Lifecycle<'a> {
    pub fn start(store: &'a Store, component: &'static str) -> Self {
        record(store, component, "start");
        Self { store, component }
    }
}

impl Drop for Lifecycle<'_> {
    fn drop(&mut self) {
        record(self.store, self.component, "stop");
    }
}
