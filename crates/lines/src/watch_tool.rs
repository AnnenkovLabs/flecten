//! The operations of the `watch` tool.

use std::sync::Arc;

use fl_atlas::lines::LedgerKey;
use fl_base::{Error, Result, time};
use fl_proto_services::lines::LinesUndo;
use fl_proto_services::lines_acts::LinesAct;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Shown, action};
use crate::line::Line;
use crate::lock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    List,
    Create,
    Update,
    Pause,
    Resume,
    Delete,
    RunNow,
}

/// Arguments of the tool.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WatchArgs {
    operation: Operation,
    id: Option<String>,
    watch: Option<Value>,
}

impl Line {
    fn list_watches(&self) -> String {
        let book = lock(&self.book);
        let rows: Vec<_> = book
            .watches
            .iter()
            .map(|watch| {
                let state = if watch.enabled { "enabled" } else { "paused" };
                format!(
                    "- {}: {} ({state})\n{}\nNews: {}",
                    watch.id, watch.title, watch.instruction, watch.news
                )
            })
            .collect();
        match rows.is_empty() {
            true => "None.".to_owned(),
            false => rows.join("\n"),
        }
    }

    async fn create_watch(self: &Arc<Self>, args: WatchArgs) -> Result<String> {
        if args.id.as_deref().is_some_and(|id| self.watch(id).is_ok()) {
            return Err(Error::invalid("Watch already exists. Use update."));
        }
        let mut fields = args.watch.unwrap_or_else(|| json!({}));
        if let (Value::Object(fields), Some(id)) = (&mut fields, args.id) {
            fields.insert("id".into(), id.into());
        }
        let id = self.save_watch(fields).await?;
        let title = self.watch(&id)?.watch.title;
        let undo = LinesUndo {
            op: "watch".to_owned(),
            data: Some(json!({ "id": id })),
        };
        let reason = format!("Created watch: {title}");
        let shown = Shown::new(LinesAct::WatchCreated);
        action(&self.book, &title, &reason, Some(undo), shown).await?;
        Ok(id)
    }

    /// Does one operation and gives the text for the model.
    pub(crate) async fn watch_operation(self: &Arc<Self>, args: WatchArgs) -> Result<String> {
        match args.operation {
            Operation::List => return Ok(self.list_watches()),
            Operation::Create => return self.create_watch(args).await,
            _ => {}
        }
        let previous = self.watch(args.id.as_deref().unwrap_or_default())?;
        let (id, title) = (previous.watch.id.clone(), previous.watch.title.clone());
        let (word, act) = match args.operation {
            Operation::Update => {
                let mut fields = json!(previous);
                if let (Value::Object(fields), Some(Value::Object(patch))) =
                    (&mut fields, args.watch)
                {
                    fields.extend(patch);
                }
                self.save_watch(fields).await?;
                ("update", LinesAct::WatchUpdated)
            }
            Operation::Delete => {
                self.remove_watch(&id).await?;
                ("delete", LinesAct::WatchDeleted)
            }
            Operation::Pause | Operation::Resume => {
                let enabled = args.operation == Operation::Resume;
                self.enable_watch(&id, enabled).await?;
                match enabled {
                    true => ("resume", LinesAct::WatchResumed),
                    false => ("pause", LinesAct::WatchPaused),
                }
            }
            _ => {
                self.background(self.start_watch(previous, time::now_ms(), None));
                return Ok(title);
            }
        };
        let undo = LinesUndo {
            op: "watch".to_owned(),
            data: Some(json!({ "id": id, "previous": previous })),
        };
        let reason = format!("Watch {word}: {title}");
        let shown = Shown::new(act);
        action(&self.book, &title, &reason, Some(undo), shown).await?;
        Ok(match args.operation {
            Operation::Update => id,
            _ => title,
        })
    }

    async fn enable_watch(&self, id: &str, enabled: bool) -> Result<()> {
        let saving = {
            let mut book = lock(&self.book);
            if let Some(watch) = book.watches.iter_mut().find(|watch| watch.id == id) {
                watch.enabled = enabled;
                if enabled {
                    // The two weeks without news count from now.
                    watch.last_report_at = Some(time::now_iso());
                }
            }
            if let Some(scout) = book.scouts.get(id).filter(|_| !enabled) {
                scout.abort.cancel();
            }
            book.save(&[LedgerKey::Watches])
        };
        saving.await
    }
}
