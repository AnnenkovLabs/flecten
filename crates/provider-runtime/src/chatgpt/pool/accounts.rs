//! Adding, removing and ordering accounts.

use fl_base::{BoxFuture, Result};
use fl_proto::chatgpt::ChatGptPriority;
use fl_provider_wire::clear_provider_rate_limits;

use super::{ChatGptPool, rate_key};
use crate::chatgpt::store::{StoredAccount, StoredAccounts, update_accounts};

impl ChatGptPool {
    pub(super) async fn update(
        &self,
        change: Box<dyn FnOnce(&mut StoredAccounts) + Send>,
    ) -> Result<()> {
        let stored = update_accounts(&self.directory()?, change).await?;
        self.lock().replace(stored);
        self.notify();
        Ok(())
    }

    /// Adds an account. Signing in again to a known one replaces its tokens.
    pub fn add(&self, account: StoredAccount) -> BoxFuture<'static, Result<()>> {
        let pool = self.clone();
        Box::pin(async move {
            let id = account.id.clone();
            pool.update(Box::new(move |stored| {
                stored.active.get_or_insert_with(|| account.id.clone());
                match stored.accounts.iter_mut().find(|a| a.id == account.id) {
                    Some(known) => {
                        let priority = known.priority;
                        *known = StoredAccount {
                            priority,
                            ..account
                        };
                    }
                    None => stored.accounts.push(account),
                }
            }))
            .await?;
            {
                let mut state = pool.lock();
                state.limits.remove(&id);
                state.resting.remove(&id);
                state.usage_at = 0;
            }
            pool.refresh_usage_later();
            Ok(())
        })
    }

    /// Signs one account out and forgets it.
    pub fn remove(&self, id: &str) -> BoxFuture<'static, Result<()>> {
        let pool = self.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let removed = id.clone();
            pool.update(Box::new(move |stored| {
                stored.accounts.retain(|a| a.id != removed);
                stored.active.take_if(|active| *active == removed);
            }))
            .await?;
            pool.lock().limits.remove(&id);
            clear_provider_rate_limits(&rate_key(&id));
            Ok(())
        })
    }

    /// Takes effect at once: the account that now comes first serves the next request.
    pub fn prioritize(
        &self,
        id: &str,
        priority: ChatGptPriority,
    ) -> BoxFuture<'static, Result<()>> {
        let pool = self.clone();
        let id = id.to_owned();
        Box::pin(async move {
            pool.update(Box::new(move |stored| {
                if let Some(account) = stored.accounts.iter_mut().find(|a| a.id == id) {
                    account.priority = Some(priority);
                }
            }))
            .await?;
            let first = {
                let state = pool.lock();
                state.order().into_iter().find(|a| state.usable(a))
            };
            match first {
                Some(first) => pool.activate(&first.id).await,
                None => Ok(()),
            }
        })
    }

    /// Signs every account out.
    pub fn clear(&self) -> BoxFuture<'static, Result<()>> {
        let pool = self.clone();
        Box::pin(async move {
            pool.cancel_login();
            for account in &pool.lock().stored.accounts {
                clear_provider_rate_limits(&rate_key(&account.id));
            }
            pool.update(Box::new(|stored| *stored = StoredAccounts::default()))
                .await?;
            pool.lock().limits.clear();
            Ok(())
        })
    }
}
