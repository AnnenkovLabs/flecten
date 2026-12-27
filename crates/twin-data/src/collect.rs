use std::collections::{BTreeSet, HashSet};
use std::thread;
use std::time::{Duration, Instant};

use fl_base::{Abort, BoxFuture, Error, Result, task, utf16};
use fl_proto_services::twin::TwinSample;

use crate::memory_sources::collect_harness_memories;
use crate::session::read_session;
use crate::sources::{SourceDiscovery, SourceMessage, safe};
use crate::sqlite::read_database;

/// Session files read at the same time.
const CONCURRENCY: usize = 8;

/// How far an import got.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainingProgress {
    pub sessions: usize,
    pub messages: usize,
    pub samples: Vec<TwinSample>,
    pub source_name: String,
}

/// Everything an import found.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainingMessages {
    pub messages: Vec<SourceMessage>,
    pub sessions: BTreeSet<String>,
    /// The selected sources, with a warning for everything that could not be read.
    pub sources: Vec<SourceDiscovery>,
}

/// The messages in the databases of one source.
pub fn source_messages(
    source: &SourceDiscovery,
    secrets: &[String],
    abort: &Abort,
) -> Result<Vec<SourceMessage>> {
    let mut found = Vec::new();
    for path in &source.databases {
        found.extend(read_database(source.source.id, path, secrets, abort)?);
    }
    Ok(found)
}

struct Import {
    messages: Vec<SourceMessage>,
    sessions: BTreeSet<String>,
    samples: Vec<TwinSample>,
    seen: HashSet<String>,
    secrets: Vec<String>,
    reported: Option<Instant>,
    on_progress: Box<dyn FnMut(TrainingProgress) + Send>,
}

impl Import {
    fn add(&mut self, items: Vec<SourceMessage>) {
        for message in items {
            if !self.seen.insert(message.digest.clone()) {
                continue;
            }
            let source = message.source_id.as_str();
            self.sessions
                .insert(format!("{source}:{}", message.session_id));
            if self.samples.len() < 16 {
                let quote = safe(&message.text, &self.secrets);
                self.samples.push(TwinSample {
                    source_id: message.source_id,
                    session_id: message.session_id.clone(),
                    quote: utf16::head(&quote, 4000).to_owned(),
                });
            }
            self.messages.push(message);
        }
    }

    fn report(&mut self, source_name: &str, force: bool) {
        let soon = self
            .reported
            .is_some_and(|at| at.elapsed() < Duration::from_millis(250));
        if !force && soon {
            return;
        }
        self.reported = Some(Instant::now());
        (self.on_progress)(TrainingProgress {
            sessions: self.sessions.len(),
            messages: self.messages.len(),
            samples: self.samples.clone(),
            source_name: source_name.to_owned(),
        });
    }

    fn warn(&self, warnings: &mut Vec<String>, what: &str, error: &Error) {
        let text = safe(&format!("{what}: {error}"), &self.secrets);
        let warning = utf16::head(&text, 1000).to_owned();
        if !warnings.contains(&warning) {
            warnings.push(warning);
        }
    }

    fn source(&mut self, source: &mut SourceDiscovery, abort: &Abort) -> Result<()> {
        abort.check()?;
        let name = source.source.name.clone();
        let id = source.source.id;
        match collect_harness_memories(id, &source.cwd, &source.home, &self.secrets, abort) {
            Ok(found) => {
                self.add(found);
                self.report(&name, true);
            }
            Err(error) => {
                abort.check()?;
                let what = "Memory store could not be read";
                self.warn(&mut source.source.warnings, what, &error);
            }
        }
        if !source.databases.is_empty() {
            match source_messages(source, &self.secrets, abort) {
                Ok(found) => {
                    self.add(found);
                    self.report(&name, true);
                }
                Err(error) => {
                    abort.check()?;
                    let what = "Session database could not be read";
                    self.warn(&mut source.source.warnings, what, &error);
                }
            }
        }
        for chunk in source.files.chunks(CONCURRENCY) {
            abort.check()?;
            let shared: &SourceDiscovery = source;
            let secrets = &self.secrets;
            let batch: Vec<Result<Vec<SourceMessage>>> = thread::scope(|scope| {
                let readers: Vec<_> = chunk
                    .iter()
                    .map(|file| scope.spawn(move || read_session(shared, file, secrets, abort)))
                    .collect();
                readers
                    .into_iter()
                    .map(|reader| {
                        let lost = |_| Err(Error::internal("The reader of a session stopped"));
                        reader.join().unwrap_or_else(lost)
                    })
                    .collect()
            });
            for items in batch {
                match items {
                    Ok(items) => self.add(items),
                    Err(error) => {
                        abort.check()?;
                        let what = "Session could not be read";
                        self.warn(&mut source.source.warnings, what, &error);
                    }
                }
            }
            self.report(&name, false);
        }
        Ok(())
    }
}

/// Reads every selected source and keeps the messages that were not processed before.
pub fn collect_training_messages(
    mut selected: Vec<SourceDiscovery>,
    processed: Vec<String>,
    secrets: Vec<String>,
    abort: Abort,
    on_progress: Box<dyn FnMut(TrainingProgress) + Send>,
) -> BoxFuture<'static, Result<TrainingMessages>> {
    task::blocking(
        "read twin sources",
        Box::new(move || {
            let mut import = Import {
                messages: Vec::new(),
                sessions: BTreeSet::new(),
                samples: Vec::new(),
                seen: processed.into_iter().collect(),
                secrets,
                reported: None,
                on_progress,
            };
            for source in &mut selected {
                import.source(source, &abort)?;
            }
            // Oldest first, so newer words are learned after what they replace.
            import.messages.sort_by_key(|message| message.said_at);
            Ok(TrainingMessages {
                messages: import.messages,
                sessions: import.sessions,
                sources: selected,
            })
        }),
    )
}
