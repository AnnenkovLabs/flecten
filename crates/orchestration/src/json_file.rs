//! A JSON file of the project that one service owns.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::fs::{read_optional, write_atomic};
use fl_base::hash::uuid;
use fl_base::{Abort, BoxFuture, Result, Serializer, task};
use serde::Serialize;
use serde_json::Value;

const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// The content of the file, read once. Edits run one after another.
pub(crate) struct JsonFile<T>(Arc<Inner<T>>);

struct Inner<T> {
    path: PathBuf,
    parse: fn(Value) -> Result<T>,
    state: Mutex<Option<T>>,
    queue: Serializer,
}

impl<T: Clone + Default + PartialEq + Serialize + Send + 'static> JsonFile<T> {
    /// `parse` checks what the file holds.
    pub(crate) fn new(path: PathBuf, parse: fn(Value) -> Result<T>) -> Self {
        let (state, queue) = (Mutex::default(), Serializer::new());
        Self(Arc::new(Inner {
            path,
            parse,
            state,
            queue,
        }))
    }

    /// The content after the edits asked for so far.
    pub(crate) fn read(&self) -> BoxFuture<'static, Result<T>> {
        let file = Arc::clone(&self.0);
        let turn = file.queue.turn(&Abort::new());
        Box::pin(async move {
            let _turn = turn.await?;
            file.load().await
        })
    }

    /// Edits the content and gives it back when it became another one. Only then the file is written.
    pub(crate) fn change(
        &self,
        edit: Box<dyn FnOnce(T) -> Result<T> + Send>,
    ) -> BoxFuture<'static, Result<Option<T>>> {
        let file = Arc::clone(&self.0);
        let work = Box::pin(async move {
            let before = file.load().await?;
            let next = edit(before.clone())?;
            if before == next {
                return Ok(None);
            }
            let mut text = serde_json::to_vec(&next)?;
            text.push(b'\n');
            write_atomic(&file.path, text, None, &Abort::new()).await?;
            *file.state() = Some(next.clone());
            Ok(Some(next))
        });
        self.0.queue.run("project file", work, &Abort::new())
    }

    /// Resolves when the edits asked for so far have ended.
    pub(crate) fn settled(&self) -> BoxFuture<'static, ()> {
        self.0.queue.settled()
    }
}

impl<T: Clone + Default + Send + 'static> Inner<T> {
    fn state(&self) -> MutexGuard<'_, Option<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn load(&self) -> Result<T> {
        if let Some(known) = self.state().clone() {
            return Ok(known);
        }
        let (path, parse) = (self.path.clone(), self.parse);
        let read = Box::new(move || {
            let Some(bytes) = read_optional(&path, MAX_BYTES)? else {
                return Ok(T::default());
            };
            let parsed = fl_base::json::from_slice(&bytes)
                .map_err(Into::into)
                .and_then(parse);
            parsed.or_else(|_| {
                // What cannot be understood is kept aside for the user.
                let mut aside = path.clone().into_os_string();
                aside.push(format!(".invalid-{}", uuid()));
                match std::fs::rename(&path, aside) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
                    _ => Ok(T::default()),
                }
            })
        });
        let loaded = task::blocking("project file", read).await?;
        *self.state() = Some(loaded.clone());
        Ok(loaded)
    }
}
