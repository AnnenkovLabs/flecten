//! Creating, changing, pausing and removing lines.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use fl_atlas::lines::{IDENTIFIER_MAX, LedgerKey, identifier};
use fl_base::{Abort, BoxFuture, Error, Result, time};
use fl_proto_services::lines::{
    LINES_FIRST_ID, LinesLine, LinesLinePatch, LinesSettings, LinesSettingsPatch,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::line::Line;
use crate::lock;
use crate::lost_tasks::at_work;
use crate::runtime::{Broken, LinesRuntime};
use crate::templates::{Creation, install};
use crate::watches;

const LINES_FILE: &str = "lines.json";
const PAUSED_FILE: &str = "paused.json";
const STOP_TASKS: Duration = Duration::from_secs(20);

/// The record with the fields of `patch` in place of its own.
fn merged<T: Serialize + DeserializeOwned>(record: &T, patch: &impl Serialize) -> Result<T> {
    let mut fields = json!(record);
    if let (Value::Object(fields), Value::Object(patch)) = (&mut fields, json!(patch)) {
        fields.extend(patch);
    }
    Ok(fl_base::json::read(fields)?)
}

impl LinesRuntime {
    /// Loads the lines, or makes the first one, with plugins and GitHub.
    pub fn init(self: &Arc<Self>) -> BoxFuture<'static, Result<()>> {
        let home = self.clone();
        Box::pin(async move {
            let configs = match home.files.read(LINES_FILE)? {
                Some(Value::Array(rows)) if !rows.is_empty() => {
                    let rows = rows.into_iter().map(LinesLine::parse);
                    rows.collect::<Result<Vec<_>, _>>()?
                }
                Some(_) => {
                    return Err(Error::invalid(format!("{LINES_FILE} holds no lines.")));
                }
                None => vec![LinesLine::parse(json!({
                    "id": LINES_FIRST_ID,
                    "name": "Lines",
                    "createdAt": time::now_iso(),
                }))?],
            };
            let paused = home.files.read(PAUSED_FILE)?;
            let paused = paused.is_some_and(|value| value["paused"] == true);
            home.all_paused.store(paused, Ordering::SeqCst);
            home.files.save(LINES_FILE, &json!(configs)).await?;
            let (mut lines, mut broken) = (Vec::new(), Vec::new());
            for (at, config) in configs.into_iter().enumerate() {
                match Line::new(&home, config.clone()) {
                    Ok(line) => lines.push(line),
                    Err(error) => broken.push(Broken { at, config, error }),
                }
            }
            if lines.is_empty() && !broken.is_empty() {
                return Err(broken.remove(0).error);
            }
            *lock(&home.lines) = lines;
            *lock(&home.broken) = broken;
            home.tell_changes();
            let learned = home.presence().learn();
            learned.await?;
            for line in home.lines() {
                line.init().await?;
            }
            home.sync_plugins().await?;
            match home.github() {
                Some(github) => github.init().await,
                None => Ok(()),
            }
        })
    }

    /// Writes the settings of the lines; `told` lets every line hear of it.
    async fn save_lines(&self, told: bool) -> Result<()> {
        let lines = self.lines();
        let mut rows: Vec<_> = lines
            .iter()
            .map(|line| lock(&line.book).line.clone())
            .collect();
        for broken in lock(&self.broken).iter() {
            rows.insert(broken.at.min(rows.len()), broken.config.clone());
        }
        self.files.save(LINES_FILE, &json!(rows)).await?;
        if told {
            let changed = lines
                .iter()
                .map(|line| line.memory.changed(LINES_FILE, false));
            futures_util::future::try_join_all(changed).await?;
        }
        self.changed();
        Ok(())
    }

    /// Makes a line from what the window sent: name, projects, shape, role and template.
    pub fn create(self: &Arc<Self>, raw: Value) -> BoxFuture<'static, Result<LinesLine>> {
        let home = self.clone();
        let work = async move {
            let creation = Creation::parse(raw)?;
            let lines = home.lines();
            let broken: Vec<_> = lock(&home.broken)
                .iter()
                .map(|b| b.config.id.clone())
                .collect();
            let known = lines.iter().map(|line| line.id.as_str());
            let known: Vec<_> = known.chain(broken.iter().map(String::as_str)).collect();
            let id = identifier(&creation.line.name, &known, IDENTIFIER_MAX);
            let line = Line::new(&home, creation.config(id)?)?;
            line.init().await?;
            if let Some(template) = &creation.template {
                install(&line, template).await?;
            }
            lock(&home.lines).push(line.clone());
            home.save_lines(true).await?;
            line.background(line.clone().greet());
            let config = lock(&line.book).line.clone();
            Ok(config)
        };
        self.updates
            .run("lines.update", Box::pin(work), &Abort::new())
    }

    /// Changes fields of a line.
    pub fn update(self: &Arc<Self>, id: &str, patch: Value) -> BoxFuture<'static, Result<()>> {
        let (home, line) = (self.clone(), self.find(id));
        Box::pin(async move {
            let patch = LinesLinePatch::parse(patch)?;
            let told = patch.name.is_some() || patch.role.is_some() || patch.projects.is_some();
            let line = line?;
            {
                let mut book = lock(&line.book);
                book.line = merged(&book.line, &patch)?;
            }
            home.save_lines(told).await
        })
    }

    /// Puts the lines in the order of `ids`, which names each once.
    pub fn reorder(self: &Arc<Self>, ids: Vec<String>) -> BoxFuture<'static, Result<()>> {
        let home = self.clone();
        Box::pin(async move {
            {
                let mut lines = lock(&home.lines);
                let once: HashSet<_> = ids.iter().collect();
                if once.len() != lines.len() || ids.len() != lines.len() {
                    return Err(Error::invalid("Include each line once."));
                }
                let ordered = ids.iter().map(|id| {
                    let line = lines.iter().find(|line| line.id == *id).cloned();
                    line.ok_or_else(|| Error::invalid("Unknown line."))
                });
                let ordered = ordered.collect::<Result<_>>()?;
                *lines = ordered;
            }
            home.save_lines(true).await
        })
    }

    /// Stops a line and deletes its chat and folder.
    pub fn remove(self: &Arc<Self>, id: &str) -> BoxFuture<'static, Result<()>> {
        let (home, id) = (self.clone(), id.to_owned());
        let work = async move {
            if home.lines().len() == 1 {
                return Err(Error::invalid("Keep at least one line."));
            }
            let line = home.find(&id)?;
            line.stop(true).await?;
            // A task that was stopped says so; what still counts as at work could not be reached.
            let (root, tasks, running) = {
                let book = lock(&line.book);
                let running = book.tasks.iter().filter(|task| at_work(task));
                let running: Vec<_> = running
                    .map(|task| format!("{} ({})", task.title, task.project))
                    .collect();
                let tasks = book.tasks.iter().map(|task| task.session_id.clone());
                (
                    book.files.root().to_owned(),
                    tasks.collect::<Vec<_>>(),
                    running,
                )
            };
            let session = &line.session_id;
            let options = &home.options;
            options.pool.close(session.clone()).await?;
            options.logs.close(session).await?;
            if !options.logs.read(session).await?.is_empty() {
                options.logs.delete(session).await?;
            }
            for task in tasks.iter().chain([session]) {
                home.inbox.clear(&line, task, None);
            }
            lock(&home.lines).retain(|other| other.id != id);
            home.save_lines(true).await?;
            // The queued writes of the line come before this.
            let files = lock(&line.book).files.clone();
            files.settled().await;
            match tokio::fs::remove_dir_all(&root).await {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Error::file("delete", &root, error));
                }
                _ => {}
            }
            if running.is_empty() {
                return Ok(());
            }
            Err(Error::invalid(format!(
                "The line is removed, but these tasks could not be stopped and may still run: {}.",
                running.join(", ")
            )))
        };
        self.updates
            .run("lines.update", Box::pin(work), &Abort::new())
    }

    /// Changes settings that all lines share.
    pub fn change(self: &Arc<Self>, patch: Value) -> BoxFuture<'static, Result<()>> {
        let home = self.clone();
        Box::pin(async move {
            let patch = LinesSettingsPatch::parse(patch)?;
            let next: LinesSettings = merged(&home.settings(), &patch)?;
            (home.options.change)(next).await?;
            if !home.settings().awareness {
                home.awareness().clear();
            }
            home.changed();
            Ok(())
        })
    }

    /// Pauses a line, or all of them without an id, and gives what became of their tasks; or lets
    /// them go on.
    pub fn pause(
        self: &Arc<Self>,
        id: Option<&str>,
        paused: bool,
    ) -> BoxFuture<'static, Result<Vec<String>>> {
        let home = self.clone();
        let one = id.map(|id| self.find(id));
        Box::pin(async move {
            let everything = one.is_none();
            let lines = match one {
                Some(line) => vec![line?],
                None => {
                    home.all_paused.store(paused, Ordering::SeqCst);
                    let value = json!({ "paused": paused });
                    home.files.save(PAUSED_FILE, &value).await?;
                    home.lines()
                }
            };
            let mut messages = Vec::new();
            for line in lines {
                if !everything {
                    lock(&line.book).channels.paused = paused;
                }
                if paused {
                    watches::pause(&line.book, true).await?;
                    let signal = Abort::timeout(STOP_TASKS);
                    messages.push(line.tasks.stop_all(&signal).await?);
                } else if !line.paused() {
                    line.resume_watches();
                }
                let saving = lock(&line.book).save(&[LedgerKey::Channels, LedgerKey::Watches]);
                saving.await?;
            }
            home.changed();
            Ok(messages)
        })
    }
}

impl Line {
    fn resume_watches(&self) {
        let mut book = lock(&self.book);
        let paused = std::mem::take(&mut book.channels.paused_watches);
        let now = time::now_iso();
        for watch in &mut book.watches {
            if paused.contains(&watch.watch.id) {
                watch.watch.enabled = true;
                // The two weeks without news count from now, else a long pause ends the watch.
                watch.last_report_at = Some(now.clone());
            }
        }
    }
}
