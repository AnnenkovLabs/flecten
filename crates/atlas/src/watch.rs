//! Following a space on disk: the nearest existing folder above it, and the space itself.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use fl_base::task;
use fl_base::utf16;
use fl_base::watch::{Watcher, watch_path};
use fl_proto_services::atlas::LocalAtlasSpace;
use indexmap::IndexSet;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

/// Hears which paths of a space changed; an empty list means the tree itself.
pub type Emit = Arc<dyn Fn(LocalAtlasSpace, Vec<String>) + Send + Sync>;

const DEBOUNCE: Duration = Duration::from_millis(200);

enum Note {
    Changed(Option<String>),
    Rearm,
}

/// Ends the watch when dropped.
pub(crate) struct Watch {
    notes: UnboundedSender<Note>,
    task: JoinHandle<()>,
    live: Arc<AtomicBool>,
}

impl Watch {
    /// Must be called inside the runtime. `generation` moves at every change.
    pub(crate) fn start(
        root: PathBuf,
        space: LocalAtlasSpace,
        generation: Arc<AtomicU64>,
        emit: Emit,
    ) -> Self {
        let (notes, receiver) = unbounded_channel();
        let live = Arc::default();
        let watchers = arm(&root, &notes, &generation, &live);
        let follow = Follow {
            root,
            space,
            generation,
            emit,
            notes: notes.clone(),
            live: live.clone(),
        };
        let task = task::spawn("atlas watch", Box::pin(follow.run(receiver, watchers)));
        Self { notes, task, live }
    }

    /// Whether every change is heard. The system may have no file watches left to give.
    pub(crate) fn is_live(&self) -> bool {
        self.live.load(Ordering::SeqCst)
    }

    pub(crate) fn changed(&self, path: &str) {
        let _ = self.notes.send(Note::Changed(Some(path.to_owned())));
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn hidden(path: &str) -> bool {
    path.split('/').any(|name| name.starts_with('.'))
}

fn arm(
    root: &Path,
    notes: &UnboundedSender<Note>,
    generation: &Arc<AtomicU64>,
    live: &AtomicBool,
) -> Vec<Watcher> {
    let mut target = root;
    while let Some(parent) = target.parent()
        && parent.symlink_metadata().is_err()
    {
        target = parent;
    }
    let mut watchers = Vec::new();
    let mut wanted = 0;
    if let (Some(parent), Some(name)) = (target.parent(), target.file_name()) {
        let name = name.to_string_lossy().into_owned();
        let notes = notes.clone();
        let generation = generation.clone();
        let on_change = move |changed: Option<String>| {
            if changed.is_none_or(|changed| changed == name) {
                generation.fetch_add(1, Ordering::SeqCst);
                let _ = notes.send(Note::Rearm);
            }
        };
        wanted += 1;
        watchers.extend(watch_path(parent, false, Box::new(on_change)));
    }
    if root.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
        let notes = notes.clone();
        let generation = generation.clone();
        let on_change = move |changed: Option<String>| {
            if changed.as_deref().is_some_and(hidden) {
                return;
            }
            generation.fetch_add(1, Ordering::SeqCst);
            let _ = notes.send(Note::Changed(changed));
        };
        wanted += 1;
        watchers.extend(watch_path(root, true, Box::new(on_change)));
    }
    live.store(watchers.len() == wanted, Ordering::SeqCst);
    watchers
}

struct Follow {
    root: PathBuf,
    space: LocalAtlasSpace,
    generation: Arc<AtomicU64>,
    emit: Emit,
    notes: UnboundedSender<Note>,
    live: Arc<AtomicBool>,
}

impl Follow {
    async fn run(self, mut receiver: UnboundedReceiver<Note>, mut watchers: Vec<Watcher>) {
        let mut pending = IndexSet::new();
        let mut due = None;
        loop {
            let wait = async {
                match due {
                    Some(due) => tokio::time::sleep_until(due).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                note = receiver.recv() => {
                    let Some(note) = note else { return };
                    match note {
                        Note::Rearm => {
                            drop(std::mem::take(&mut watchers));
                            watchers = arm(&self.root, &self.notes, &self.generation, &self.live);
                        }
                        Note::Changed(Some(path)) => {
                            if hidden(&path) {
                                continue;
                            }
                            if (1..=400).contains(&utf16::len(&path)) {
                                pending.insert(path);
                            }
                        }
                        Note::Changed(None) => {}
                    }
                    due = Some(tokio::time::Instant::now() + DEBOUNCE);
                }
                () = wait => {
                    due = None;
                    (self.emit)(self.space, pending.drain(..).collect());
                }
            }
        }
    }
}
