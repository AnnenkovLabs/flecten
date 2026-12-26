//! The signed-in accounts as the secret store keeps them.

use std::path::Path;

use fl_base::fs::FileLock;
use fl_base::json::js_f64;
use fl_base::paths::project_paths;
use fl_base::{Abort, BoxFuture, Result};
use fl_config::{Secrets, load_secrets, save_secrets};
use fl_proto::chatgpt::ChatGptPriority;
use serde::{Deserialize, Serialize};

const SECRET: &str = "chatgpt.accounts";

/// One account with its tokens. It has no `Debug`, so that tokens never reach a log.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAccount {
    pub id: String,
    pub account_id: String,
    pub email: String,
    pub plan: String,
    pub access_token: String,
    pub refresh_token: String,
    /// Epoch milliseconds.
    #[serde(serialize_with = "js_f64")]
    pub expires_at: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_out: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<ChatGptPriority>,
}

impl StoredAccount {
    pub(crate) fn is_signed_out(&self) -> bool {
        self.signed_out == Some(true)
    }

    fn is_usable_record(&self) -> bool {
        [
            &self.id,
            &self.account_id,
            &self.access_token,
            &self.refresh_token,
        ]
        .iter()
        .all(|field| !field.is_empty())
    }
}

/// Every account and the one that serves.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StoredAccounts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<String>,
    pub accounts: Vec<StoredAccount>,
}

/// The accounts stored for a directory.
pub fn read_accounts(directory: &Path) -> BoxFuture<'static, StoredAccounts> {
    let load = load_secrets(directory, vec![SECRET.to_owned()]);
    Box::pin(async move {
        let secrets = load.await;
        let Some(text) = secrets.get(SECRET) else {
            return StoredAccounts::default();
        };
        // A damaged record cannot be used; signing in again replaces it.
        fl_base::json::parse_as::<StoredAccounts>(text)
            .ok()
            .filter(|stored| stored.accounts.iter().all(StoredAccount::is_usable_record))
            .unwrap_or_default()
    })
}

/// The lock shared by all processes of this directory, held across a read and its write.
pub(super) fn lock_accounts(directory: &Path) -> BoxFuture<'static, Result<FileLock>> {
    let path = project_paths(directory)
        .flecten
        .join("chatgpt-accounts.lock");
    FileLock::acquire(&path, &Abort::new())
}

pub(super) async fn write_accounts(directory: &Path, stored: &StoredAccounts) -> Result<()> {
    if stored.accounts.is_empty() {
        return save_secrets(directory, Secrets::new(), vec![SECRET.to_owned()]).await;
    }
    let text = fl_base::json::stringify(&serde_json::to_value(stored)?);
    let secrets = Secrets::from([(SECRET.to_owned(), text)]);
    save_secrets(directory, secrets, Vec::new()).await
}

/// Reads, changes and writes the accounts under their lock.
pub fn update_accounts(
    directory: &Path,
    change: Box<dyn FnOnce(&mut StoredAccounts) + Send>,
) -> BoxFuture<'static, Result<StoredAccounts>> {
    let directory = directory.to_owned();
    Box::pin(async move {
        let _lock = lock_accounts(&directory).await?;
        let mut stored = read_accounts(&directory).await;
        change(&mut stored);
        write_accounts(&directory, &stored).await?;
        Ok(stored)
    })
}
