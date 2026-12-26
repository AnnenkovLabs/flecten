//! The dictionary: the public entries and those the user keeps in the memory of the project.

use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Error, Result, json, utf16};
use fl_context::dictionary::PublicDictionary;
use fl_events::memory::{MemoryEvidence, MemoryPriority, MemoryRole, MemoryStatus, MemoryWrite};
use fl_memory::{memory_active, memory_digest, safe_memory_text};
use fl_ports::{DictionaryPort, MemoryPort};
use fl_proto::dictionary::{
    DictionaryDelete, DictionaryRecord, DictionarySnapshot, DictionarySource, DictionaryWrite,
};
use fl_store::pages::KnownSecrets;

const CREDENTIAL: &str = "The definition contains a credential. Remove it before saving.";
const NOT_FOUND: &str = "Local definition not found. Reload the dictionary.";

/// Local entries are records of the memory, with its audit, secrets and revisions.
pub struct ProjectDictionary {
    public: PublicDictionary,
    memory: Arc<dyn MemoryPort>,
    secrets: KnownSecrets,
}

impl ProjectDictionary {
    pub(crate) async fn open(
        cwd: &Path,
        memory: Arc<dyn MemoryPort>,
        secrets: KnownSecrets,
    ) -> Arc<Self> {
        let public = PublicDictionary::new(cwd);
        public.load().await;
        Arc::new(Self {
            public,
            memory,
            secrets,
        })
    }

    /// The public entries, then the local ones.
    pub async fn snapshot(&self) -> Result<DictionarySnapshot> {
        let mut snapshot = self.public.snapshot();
        let records = self.memory.list().await?;
        let local = records.into_iter().filter(memory_active);
        snapshot.entries.extend(local.filter_map(|record| {
            Some(DictionaryRecord {
                source: Some(DictionarySource::Local),
                revision: Some(record.revision),
                ..record.dictionary?
            })
        }));
        Ok(snapshot)
    }

    /// Saves a local entry of the user.
    pub async fn save(&self, input: DictionaryWrite) -> Result<DictionarySnapshot> {
        let entry = input.entry;
        let quote = json::stringify(&serde_json::to_value(&entry)?);
        if safe_memory_text(&quote, &(self.secrets)()) != quote {
            return Err(Error::invalid(CREDENTIAL));
        }
        let key = format!("dictionary/{}", entry.id);
        let expected = input.expected_revision.unwrap_or(0);
        let records = self.memory.list().await?;
        // An entry that was forgotten may be written again as a new one.
        let forgotten = records
            .iter()
            .find(|record| record.key == key)
            .filter(|record| expected == 0 && record.status == MemoryStatus::Forgotten);
        let write = MemoryWrite {
            key,
            kind: "vocabulary".into(),
            summary: entry.term.clone(),
            content: entry.definition.clone(),
            reason: "Definition explicitly saved by the user in Memory and dictionary.".into(),
            cues: entry.aliases.iter().take(16).cloned().collect(),
            topics: None,
            applies_when: None,
            priority: MemoryPriority::Normal,
            sources: vec![MemoryEvidence {
                session_id: "dictionary-editor".into(),
                role: MemoryRole::User,
                quote: utf16::head(&quote, 4_000).to_owned(),
                digest: memory_digest(&quote),
                reference: format!("dictionary-editor:{}", entry.id),
            }],
            expires_at: None,
            expected_revision: Some(forgotten.map_or(expected, |record| record.revision)),
            dictionary: Some(entry),
        };
        self.memory.put(write).await?;
        self.snapshot().await
    }

    /// Forgets a local entry.
    pub async fn forget(&self, input: DictionaryDelete) -> Result<DictionarySnapshot> {
        let key = format!("dictionary/{}", input.id);
        let records = self.memory.list().await?;
        let record = records
            .iter()
            .find(|record| {
                let entry = record.dictionary.as_ref();
                record.key == key && entry.is_some_and(|entry| entry.id == input.id)
            })
            .ok_or_else(|| Error::invalid(NOT_FOUND))?;
        self.memory
            .forget(&record.id, input.expected_revision)
            .await?;
        self.snapshot().await
    }

    /// Loads the public entries again.
    pub async fn sync(&self) -> Result<DictionarySnapshot> {
        self.public.sync_public(&Abort::new()).await?;
        self.snapshot().await
    }

    /// Loads the public entries when they are old.
    pub(crate) fn refresh(&self) -> BoxFuture<'static, Result<DictionarySnapshot>> {
        self.public.refresh_if_stale(&Abort::new())
    }
}

impl DictionaryPort for ProjectDictionary {
    fn list(&self) -> BoxFuture<'_, Result<Vec<DictionaryRecord>>> {
        Box::pin(async { Ok(self.snapshot().await?.entries) })
    }
}
