//! Progress of moving data from the previous product's folders.

use serde::{Deserialize, Serialize};

use crate::check::ensure;
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(MigrationPhase { Required = "required", Running = "running", Failed = "failed", Complete = "complete" });
str_enum!(MigrationStep { Inspect = "inspect", Backup = "backup", Merge = "merge", Verify = "verify", Publish = "publish" });
str_enum!(StorageMigrationCommandKind { Migrate = "storage.migrate", Accept = "storage.accept", Status = "storage.status", Repair = "storage.repair" });

/// A record of the migration that cannot be read any more.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageMigrationDamage {
    pub path: String,
    /// Whether `storage.repair` may set it aside.
    pub can_repair: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageMigrationState {
    /// Always 1.
    pub version: u64,
    pub phase: MigrationPhase,
    pub step: MigrationStep,
    pub completed: u64,
    pub total: u64,
    pub paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_path: Option<String>,
    pub backups: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damaged: Option<StorageMigrationDamage>,
}

/// Payload of `storage.migration`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageMigrationEvent {
    pub migration: StorageMigrationState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageMigrationCommand {
    #[serde(rename = "type")]
    pub kind: StorageMigrationCommandKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

impl Validate for StorageMigrationState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.version == 1,
            path,
            "version",
            "Invalid input: expected 1",
        )
    }
}

parsed!(StorageMigrationState);
