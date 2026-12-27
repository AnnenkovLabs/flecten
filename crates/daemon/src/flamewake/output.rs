//! What the engine says and what its end means, with keys masked everywhere.

use fl_base::redact::register_secret;
use fl_base::task;
use fl_daemon_core::wire;
use fl_proto_services::flamewake::{
    FlamewakeCheck, FlamewakeRunStatus, FlamewakeState, FlamewakeTell,
};
use serde_json::Value;

use super::commands::save_key;
use super::engine::Flamewake;
use super::history::History;

const STOPPED: &str = "Flamewake stopped working.";
/// The engine exits with this code when a restart cannot help.
const NO_RESTART: i32 = 3;

impl Flamewake {
    pub(super) fn register(&self, key: &str) {
        let mut inner = self.lock();
        if !key.is_empty() && !inner.secrets.iter().any(|(known, _)| known == key) {
            let guard = register_secret(key);
            inner.secrets.push((key.to_owned(), guard));
        }
    }

    pub(super) fn mask(&self, text: &str) -> String {
        let inner = self.lock();
        let mut text = text.to_owned();
        for (key, _) in &inner.secrets {
            text = text.replace(key, "[redacted]");
        }
        text
    }

    fn mask_value(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.mask(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.mask_value(item)),
            Value::Object(fields) => fields.values_mut().for_each(|item| self.mask_value(item)),
            _ => {}
        }
    }

    pub(super) fn exited(&self, code: Option<i32>) {
        self.lock().child = None;
        self.models.stop();
        self.pass.stop();
        self.fail_tasks();
        if !self.lock().enabled {
            return;
        }
        let engine = self.this.clone();
        let restart = Box::new(move || {
            task::spawn(
                "flamewake restart",
                Box::pin(async move {
                    if let Some(engine) = engine.upgrade() {
                        let _change = engine.changes.lock().await;
                        engine.spawn().await;
                    }
                }),
            );
        });
        let gave_up = code == Some(NO_RESTART) || !self.lock().restarts.schedule(restart);
        if gave_up {
            let needs = self.lock().needs.clone();
            let error = if needs.is_empty() {
                STOPPED.to_owned()
            } else {
                needs
            };
            self.change(FlamewakeRunStatus::Failed, Some(error));
        } else {
            self.lock().history = History::default();
            self.change(FlamewakeRunStatus::Starting, None);
        }
    }

    pub(super) fn fail_tasks(&self) {
        self.tasks.fail_all(&self.options.lines, STOPPED);
    }

    pub(super) fn receive(&self, text: &str) {
        let tell = serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|mut value| {
                self.mask_value(&mut value);
                FlamewakeTell::parse(value).ok()
            });
        let Some(tell) = tell else {
            return self.log("Invalid engine output.");
        };
        if let FlamewakeTell::Finished { task, ok, text } = &tell {
            return self.tasks.finish(&self.options.lines, task, *ok, text);
        }
        if !self.lock().enabled {
            return;
        }
        match tell {
            FlamewakeTell::Unthink { id } => self.models.unthink(&id),
            FlamewakeTell::Models { .. } => {}
            FlamewakeTell::Pass { id, to, text } => self.pass.accept(id, to, text),
            tell @ FlamewakeTell::Think { .. } => self.models.think(tell),
            tell => self.publish(tell),
        }
    }

    /// The engine goes back to the old key by itself when the new one does not work.
    fn key_checked(&self, works: bool) {
        let Some(key) = self.lock().new_key.take().filter(|_| works) else {
            return;
        };
        let engine = self.this.clone();
        task::spawn(
            "flamewake key",
            Box::pin(async move {
                if let Some(engine) = engine.upgrade()
                    && let Err(error) = save_key(&engine.options.profile, &key).await
                {
                    engine.log(&format!("The new key was not saved: {}", error.message));
                }
            }),
        );
    }

    fn publish(&self, tell: FlamewakeTell) {
        if let FlamewakeTell::Hello { settings, .. } = &tell {
            self.lock().restarts.recovered();
            self.keep(settings.key || settings.model.is_some());
            self.change(FlamewakeRunStatus::On, None);
        }
        if let FlamewakeTell::State { state, text } = &tell
            && *state == FlamewakeState::Needs
        {
            self.lock().needs.clone_from(text);
        }
        if let FlamewakeTell::Check {
            what: FlamewakeCheck::Key,
            ok,
            ..
        } = &tell
        {
            self.key_checked(*ok);
        }
        self.lock().history.remember(&tell);
        let event = wire::flamewake_tell(&tell);
        match tell {
            FlamewakeTell::Level { .. } => self.options.registry.live(event, true),
            FlamewakeTell::Heard { .. } | FlamewakeTell::Behind | FlamewakeTell::Fuse { .. } => {
                self.options.registry.live(event, false);
            }
            _ => self.options.registry.announce(&event),
        }
    }
}
