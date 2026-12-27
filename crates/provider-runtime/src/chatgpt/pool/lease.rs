//! Which account takes the next request, and the renewal of its tokens.

use std::collections::HashSet;
use std::time::Duration;

use fl_base::error::LimitKind;
use fl_base::time::now_ms;
use fl_base::{BoxFuture, Result};

use super::ChatGptPool;
use crate::chatgpt::store::{StoredAccount, lock_accounts, read_accounts, write_accounts};
use crate::chatgpt::tokens::{RefreshReply, refresh_tokens};

const EARLY_REFRESH_MS: f64 = 5.0 * 60_000.0;
const UNKNOWN_RESET_MS: i64 = 3_600_000;
const REST: Duration = Duration::from_secs(10 * 60);

fn expiring(account: &StoredAccount) -> bool {
    account.expires_at - now_ms() as f64 <= EARLY_REFRESH_MS
}

impl ChatGptPool {
    /// The account for the next request, or nothing when none outside `skip` can serve. An
    /// account whose tokens cannot be renewed now is passed over; that error is returned only
    /// when no other serves.
    pub fn lease(
        &self,
        skip: HashSet<String>,
    ) -> BoxFuture<'static, Result<Option<StoredAccount>>> {
        let pool = self.clone();
        Box::pin(async move {
            let mut skip = skip;
            let mut failure = None;
            let mut reloaded = false;
            loop {
                let chosen = {
                    let state = pool.lock();
                    let order = state.order().into_iter();
                    order
                        .into_iter()
                        .find(|a| state.usable(a) && !skip.contains(&a.id))
                };
                let Some(chosen) = chosen else {
                    if reloaded {
                        return failure.map_or(Ok(None), Err);
                    }
                    reloaded = true;
                    pool.reload().await;
                    continue;
                };
                match pool.fresh(chosen.clone()).await {
                    Ok(Some(fresh)) => {
                        pool.activate(&fresh.id).await?;
                        return Ok(Some(fresh));
                    }
                    // Signed out while renewing: take the next one.
                    Ok(None) => {
                        skip.insert(chosen.id);
                    }
                    Err(error) => {
                        skip.insert(chosen.id);
                        failure.get_or_insert(error);
                    }
                }
            }
        })
    }

    /// New tokens for an account; nothing once it is signed out. The renewal runs to its end
    /// even when the caller stops waiting, so a rotated token is never lost.
    pub fn refresh(
        &self,
        used: StoredAccount,
    ) -> BoxFuture<'static, Result<Option<StoredAccount>>> {
        let pool = self.clone();
        fl_base::task::detached(
            "chatgpt token renewal",
            Box::pin(async move { pool.rotate(used).await }),
        )
    }

    async fn rotate(&self, used: StoredAccount) -> Result<Option<StoredAccount>> {
        let directory = self.directory()?;
        let auth = self.lock().endpoints.auth.clone();
        let lock = lock_accounts(&directory).await?;
        let mut stored = read_accounts(&directory).await;
        let mut result = None;
        if let Some(current) = stored.accounts.iter_mut().find(|a| a.id == used.id)
            && !current.is_signed_out()
        {
            // Another caller or process may have renewed it while we waited for the lock.
            if current.access_token != used.access_token && !expiring(current) {
                result = Some(current.clone());
            } else {
                match refresh_tokens(&auth, self.proxy(), &current.refresh_token).await? {
                    RefreshReply::Renewed(renewal) => {
                        renewal.apply(current);
                        result = Some(current.clone());
                    }
                    RefreshReply::Refused(code) => {
                        let again = if code.as_deref() == Some("refresh_token_reused") {
                            let again = read_accounts(&directory).await.accounts;
                            again.into_iter().find(|a| {
                                a.id == used.id && a.refresh_token != current.refresh_token
                            })
                        } else {
                            None
                        };
                        match again {
                            Some(again) => {
                                *current = again;
                                result = Some(current.clone());
                            }
                            None => current.signed_out = Some(true),
                        }
                    }
                }
            }
        }
        write_accounts(&directory, &stored).await?;
        drop(lock);
        self.lock().replace(stored);
        self.notify();
        Ok(result)
    }

    pub(in crate::chatgpt) async fn fresh(
        &self,
        account: StoredAccount,
    ) -> Result<Option<StoredAccount>> {
        if !expiring(&account) {
            return Ok(Some(account));
        }
        match self.refresh(account.clone()).await {
            // An early renewal that fails costs nothing while the old token still works.
            Err(_) if account.expires_at > now_ms() as f64 => Ok(Some(account)),
            renewed => renewed,
        }
    }

    /// Accounts for a call outside the chat, `prefer` first. Limited ones stay candidates,
    /// because dictation and the model list have limits of their own.
    pub(in crate::chatgpt) fn candidates(&self, prefer: Option<&str>) -> Vec<StoredAccount> {
        let state = self.lock();
        let mut order = state.order();
        order.retain(|a| !a.is_signed_out());
        order.sort_by_key(|a| {
            if Some(a.id.as_str()) == prefer {
                0
            } else if state.limited(&a.id) {
                2
            } else {
                1
            }
        });
        order
    }

    pub(super) async fn activate(&self, id: &str) -> Result<()> {
        if self.lock().stored.active.as_deref() == Some(id) {
            return Ok(());
        }
        let id = id.to_owned();
        self.update(Box::new(move |stored| stored.active = Some(id)))
            .await
    }

    /// Marks an account as out of usage until `reset_at`, or for an hour without one.
    pub fn limit(&self, id: &str, reset_at: Option<i64>, kind: LimitKind) {
        let until = reset_at.unwrap_or_else(|| now_ms() + UNKNOWN_RESET_MS) as f64;
        self.lock().limits.entry(id.to_owned()).or_default().limited = Some((until, kind));
        self.notify();
    }

    /// Puts an account behind all others for a while: it refused without saying until when.
    pub fn rest(&self, id: &str) {
        let until = now_ms() + REST.as_millis() as i64;
        self.lock().resting.insert(id.to_owned(), until);
    }

    /// The limit that ends first, when every signed-in account has one.
    pub fn soonest_reset(&self) -> Option<(i64, LimitKind)> {
        let state = self.lock();
        let signed_in = state.stored.accounts.iter().filter(|a| !a.is_signed_out());
        if !signed_in.clone().all(|a| state.limited(&a.id)) {
            return None;
        }
        signed_in
            .filter_map(|a| state.limits.get(&a.id)?.limited)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(until, kind)| (until as i64, kind))
    }
}
