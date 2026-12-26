//! `<profile>/computers/led.json`: the chats led on other computers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use fl_base::hash::uuid;
use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Result, Serializer, fs};
use fl_move::drop_commit;
use serde::{Deserialize, Serialize};

use crate::led_wire::LedEntry;
use crate::store::Log;
use crate::util::{lock, turn};

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Stored {
    pub(crate) chats: Vec<LedEntry>,
    /// Folders made on other computers, by computer and the folder here.
    pub(crate) folders: BTreeMap<String, String>,
}

pub(crate) fn folder_key(computer: &str, leader_cwd: &str) -> String {
    format!("{computer}\n{leader_cwd}")
}

pub(crate) struct LedStore {
    path: PathBuf,
    stored: Mutex<Stored>,
    writing: Serializer,
    log: Log,
}

fn read(path: &Path) -> Result<Stored> {
    let stored: Stored = fl_base::json::from_str(&std::fs::read_to_string(path)?)?;
    stored.chats.iter().try_for_each(LedEntry::check)?;
    Ok(stored)
}

impl LedStore {
    pub(crate) fn new(profile: &Path, log: Log) -> Self {
        let path = profile.join("computers").join("led.json");
        let stored = match path.exists().then(|| read(&path)) {
            None => Stored::default(),
            Some(Ok(stored)) => stored,
            Some(Err(error)) => {
                log(&format!("led: {}", redact(&error.to_string())));
                // Kept aside: the next write would replace what it held.
                let mut aside = path.clone().into_os_string();
                aside.push(format!(".invalid-{}", uuid()));
                if let Err(error) = std::fs::rename(&path, aside) {
                    log(&format!("led: {}", redact(&error.to_string())));
                }
                Stored::default()
            }
        };
        Self {
            path,
            stored: Mutex::new(stored),
            writing: Serializer::new(),
            log,
        }
    }

    pub(crate) fn chats(&self) -> Vec<LedEntry> {
        lock(&self.stored).chats.clone()
    }

    pub(crate) fn made(&self, computer: &str, leader_cwd: &str) -> Option<String> {
        let key = folder_key(computer, leader_cwd);
        lock(&self.stored).folders.get(&key).cloned()
    }

    pub(crate) fn keep_folder(
        &self,
        computer: &str,
        leader_cwd: &str,
        made: String,
    ) -> BoxFuture<'static, Result<()>> {
        let key = folder_key(computer, leader_cwd);
        lock(&self.stored).folders.insert(key, made);
        self.save()
    }

    pub(crate) fn put(&self, entry: LedEntry) -> BoxFuture<'static, Result<()>> {
        {
            let mut stored = lock(&self.stored);
            stored.chats.retain(|known| known.chat != entry.chat);
            stored.chats.push(entry);
        }
        self.save()
    }

    /// Changes one chat and saves only when something differs.
    pub(crate) async fn patch(&self, chat: &str, change: impl FnOnce(&mut LedEntry)) -> Result<()> {
        let known = lock(&self.stored)
            .chats
            .iter()
            .find(|entry| entry.chat == chat)
            .cloned();
        let Some(known) = known else { return Ok(()) };
        let mut entry = known.clone();
        change(&mut entry);
        if entry == known {
            return Ok(());
        }
        // Nothing can be applied any more: the commit it would be read against may go.
        let release = entry.base.is_none();
        self.put(entry).await?;
        if release {
            self.release(&known).await;
        }
        Ok(())
    }

    pub(crate) async fn remove(&self, matching: impl Fn(&LedEntry) -> bool) -> Result<()> {
        let gone: Vec<LedEntry> = {
            let mut stored = lock(&self.stored);
            let (gone, kept) = std::mem::take(&mut stored.chats)
                .into_iter()
                .partition(|entry| matching(entry));
            stored.chats = kept;
            gone
        };
        self.save().await?;
        futures_util::future::join_all(gone.iter().map(|entry| self.release(entry))).await;
        Ok(())
    }

    async fn release(&self, entry: &LedEntry) {
        if entry.base.is_none() {
            return;
        }
        if let Err(error) = drop_commit(Path::new(&entry.leader_cwd), &entry.chat).await {
            (self.log)(&format!("led: {}", redact(&error.to_string())));
        }
    }

    /// A folder made there that was taken away again is not offered to the next start.
    pub(crate) async fn forget_folder(
        &self,
        computer: &str,
        leader_cwd: &str,
        cwd: &str,
    ) -> Result<()> {
        {
            let mut stored = lock(&self.stored);
            let key = folder_key(computer, leader_cwd);
            let used = stored
                .chats
                .iter()
                .any(|entry| entry.computer == computer && entry.cwd == cwd);
            if used || stored.folders.get(&key).map(String::as_str) != Some(cwd) {
                return Ok(());
            }
            stored.folders.remove(&key);
        }
        self.save().await
    }

    /// Fails when nothing was written: a request must not answer that it was kept.
    fn save(&self) -> BoxFuture<'static, Result<()>> {
        let line = serde_json::to_string(&*lock(&self.stored)).map(|line| line + "\n");
        let path = self.path.clone();
        let waiting = turn(&self.writing);
        Box::pin(async move {
            let _turn = waiting.await?;
            fs::write_atomic(&path, line?.into_bytes(), Some(0o600), &Abort::new()).await
        })
    }

    pub(crate) async fn settled(&self) {
        let _ = turn(&self.writing).await;
    }
}
