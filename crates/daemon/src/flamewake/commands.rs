//! The `flamewake.*` commands, answered by the daemon.

use std::path::Path;
use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Result};
use fl_config::{load_secrets, save_secrets};
use fl_daemon_core::{Stream, wire};
use fl_ports::CommandInput;
use fl_proto_services::flamewake::{FlamewakeAsk, FlamewakeSettingName};
use serde_json::{Value, json};

use super::engine::{Flamewake, KEY};

const OWN: [&str; 3] = ["flamewake.state", "flamewake.enable", "flamewake.ask"];

impl Flamewake {
    /// Answers a command of Flamewake; nothing lets any other go its usual way.
    pub fn command(
        self: &Arc<Self>,
        command: &CommandInput,
        request_id: &str,
        stream: Option<&Arc<Stream>>,
    ) -> Option<BoxFuture<'static, JsonObject>> {
        if !OWN.contains(&command.kind()) {
            return None;
        }
        let (this, command) = (Arc::clone(self), command.clone());
        let (id, stream) = (request_id.to_owned(), stream.cloned());
        // Its own task: the work goes on although nobody waits for the answer.
        let work = fl_base::task::detached(
            "flamewake command",
            Box::pin(async move {
                let _change = this.changes.lock().await;
                this.answer(&command, &id, stream).await
            }),
        );
        let id = request_id.to_owned();
        Some(Box::pin(async move {
            work.await.unwrap_or_else(|_| {
                wire::failed_response(&id, "Flamewake could not complete the request.")
            })
        }))
    }

    pub(super) async fn save(&self, on: bool) -> Result<()> {
        let data = format!("{}\n", json!({ "enabled": on })).into_bytes();
        fl_base::fs::write_atomic(&self.settings, data, Some(0o600), &Abort::new()).await
    }

    /// Flamewake starts together with Flecten only after its setup got to a model: a first run that
    /// was left in the middle must not come back at every start.
    pub(super) fn keep(&self, set_up: bool) {
        self.lock().set_up = set_up;
        let engine = self.this.clone();
        fl_base::task::spawn(
            "flamewake settings",
            Box::pin(async move {
                let Some(engine) = engine.upgrade() else {
                    return;
                };
                let _change = engine.changes.lock().await;
                let (enabled, set_up) = {
                    let inner = engine.lock();
                    (inner.enabled, inner.set_up)
                };
                if enabled && let Err(error) = engine.save(set_up).await {
                    engine.log(&error.to_string());
                }
            }),
        );
    }

    async fn answer(
        &self,
        command: &CommandInput,
        id: &str,
        stream: Option<Arc<Stream>>,
    ) -> Result<JsonObject> {
        let failed = |error| Ok(wire::failed_response(id, error));
        let mut reply = object(json!({ "type": "response", "ok": true, "requestId": id }));
        if command.kind() == "flamewake.enable" && self.path.is_some() {
            let Some(on) = command.get("on").and_then(Value::as_bool) else {
                return failed("Choose on or off.");
            };
            // On is saved when the engine says that it has a model: see `keep`.
            if !on {
                self.save(false).await?;
            }
            self.enable(on).await;
        }
        if command.kind() == "flamewake.ask" {
            let ask = command.get("ask").cloned().unwrap_or_default();
            let ask = match FlamewakeAsk::parse(ask) {
                Ok(FlamewakeAsk::Ready) | Err(_) => return failed("Invalid Flamewake request."),
                Ok(ask) => ask,
            };
            if let FlamewakeAsk::Home { on } = ask {
                if let Some(stream) = stream.filter(|stream| stream.is_local()) {
                    self.home(&stream, on);
                }
                return Ok(reply);
            }
            if self.lock().child.is_none() {
                return failed("Flamewake is not running.");
            }
            if let FlamewakeAsk::Set {
                name: FlamewakeSettingName::Key,
                value,
            } = &ask
            {
                let Some(key) = value.as_str() else {
                    return failed("Enter a key.");
                };
                self.register(key);
                let saved = load_secrets(&self.options.profile, vec![KEY.to_owned()]).await;
                let has_other = saved
                    .get(KEY)
                    .is_some_and(|old| !old.is_empty() && old != key);
                let waits = has_other && !key.is_empty();
                self.lock().new_key = waits.then(|| key.to_owned());
                if !waits {
                    save_key(&self.options.profile, key).await?;
                }
            }
            if ask == FlamewakeAsk::Clear {
                self.lock().history.clear_talk();
            }
            self.send(&ask)?;
            return Ok(reply);
        }
        let models = match self.path {
            Some(_) => Some(self.models.list().await),
            None => None,
        };
        let inner = self.lock();
        reply.extend(object(json!(inner.status)));
        let history: Vec<_> = models.into_iter().chain(inner.history.list()).collect();
        reply.insert("history".into(), json!(history));
        Ok(reply)
    }

    /// A page in front of the person shows the answers itself.
    fn home(&self, stream: &Arc<Stream>, on: bool) {
        let key = Arc::as_ptr(stream) as usize;
        let changed = {
            let mut inner = self.lock();
            let before = inner.homes.is_empty();
            match on {
                true => inner.homes.insert(key),
                false => inner.homes.remove(&key),
            };
            before != inner.homes.is_empty()
        };
        if on {
            let (this, stream_key) = (self.this.clone(), Arc::downgrade(stream));
            stream.on_detach(Box::new(move || {
                if let (Some(this), Some(stream)) = (this.upgrade(), stream_key.upgrade()) {
                    this.home(&stream, false);
                }
            }));
        }
        if changed {
            self.write(&FlamewakeAsk::Home { on });
        }
    }
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

/// Keeps the key for the next start; an empty one is forgotten.
pub(super) async fn save_key(profile: &Path, key: &str) -> Result<()> {
    let (updates, deletes) = match key {
        "" => (Default::default(), vec![KEY.to_owned()]),
        key => (
            [(KEY.to_owned(), key.to_owned())].into_iter().collect(),
            Vec::new(),
        ),
    };
    save_secrets(profile, updates, deletes).await.map(drop)
}
