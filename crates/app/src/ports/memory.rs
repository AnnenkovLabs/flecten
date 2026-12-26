//! The memory of the project, shared by all of its chats.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fl_base::{BoxFuture, Result};
use fl_events::memory::{
    MemoryReconciliation, MemoryReconciliationResult, MemoryRecord, MemoryWrite,
};
use fl_memory::memory_active;
use fl_ports::MemoryPort;
use fl_store::memory::MemoryStore;
use fl_store::pages::KnownSecrets;

/// The store, which also counts the records in force for the settings window.
pub(crate) struct ProjectMemory {
    store: MemoryStore,
    count: AtomicUsize,
}

impl ProjectMemory {
    pub fn open(cwd: &Path, secrets: KnownSecrets) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            store: MemoryStore::new(cwd, secrets)?,
            count: AtomicUsize::new(0),
        }))
    }

    /// Records in force at the last read.
    pub fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }

    async fn refresh(&self) -> Result<Vec<MemoryRecord>> {
        let records = self.store.list().await?;
        let count = records
            .iter()
            .filter(|record| memory_active(record))
            .count();
        self.count.store(count, Ordering::Relaxed);
        Ok(records)
    }
}

impl MemoryPort for ProjectMemory {
    fn list(&self) -> BoxFuture<'_, Result<Vec<MemoryRecord>>> {
        Box::pin(self.refresh())
    }

    fn put(&self, write: MemoryWrite) -> BoxFuture<'_, Result<MemoryRecord>> {
        Box::pin(async move {
            let record = self.store.put(write).await?;
            self.refresh().await?;
            Ok(record)
        })
    }

    fn forget<'a>(
        &'a self,
        id: &'a str,
        expected_revision: u64,
    ) -> BoxFuture<'a, Result<MemoryRecord>> {
        Box::pin(async move {
            let record = self.store.forget(id, expected_revision).await?;
            self.refresh().await?;
            Ok(record)
        })
    }

    fn reconcile(
        &self,
        change: MemoryReconciliation,
    ) -> BoxFuture<'_, Result<MemoryReconciliationResult>> {
        Box::pin(async move {
            let result = self.store.reconcile(change).await?;
            self.refresh().await?;
            Ok(result)
        })
    }
}
