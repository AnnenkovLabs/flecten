//! The sign-in that waits for the browser.

use fl_base::Result;
use fl_proto::chatgpt::ChatGptLogin;

use super::ChatGptPool;
use crate::chatgpt::oauth::{ChatGptLoginComplete, start_login};

impl ChatGptPool {
    /// Sends sign-in, renewal and account calls through the proxy of the provider.
    pub(crate) fn use_proxy(&self, proxy: Option<String>) {
        self.lock().proxy = proxy;
    }

    pub(in crate::chatgpt) fn proxy(&self) -> Option<String> {
        self.lock().proxy.clone()
    }

    /// Starts a sign-in; `state` then holds the address to open. Needs a tokio runtime.
    pub fn login(&self, complete: ChatGptLoginComplete) -> Result<()> {
        self.cancel_login();
        let (auth, id) = {
            let mut state = self.lock();
            state.ids += 1;
            (state.endpoints.auth.clone(), state.ids)
        };
        let pool = self.clone();
        let finished = Box::new(move |error: Option<String>| {
            {
                let mut state = pool.lock();
                if state
                    .flow
                    .as_ref()
                    .is_none_or(|(current, _)| *current != id)
                {
                    return;
                }
                state.flow = None;
                state.login = match error {
                    Some(error) => ChatGptLogin::Error { error },
                    None => ChatGptLogin::Idle,
                };
            }
            pool.notify();
        });
        let flow = start_login(&auth, self.proxy(), complete, finished)?;
        {
            let mut state = self.lock();
            state.login = ChatGptLogin::Pending {
                url: flow.url.clone(),
            };
            state.flow = Some((id, flow));
        }
        self.notify();
        Ok(())
    }

    /// Stops a sign-in that is waiting and clears its error.
    pub fn cancel_login(&self) {
        let changed = {
            let mut state = self.lock();
            if let Some((_, flow)) = state.flow.take() {
                flow.cancel();
            }
            let changed = state.login != ChatGptLogin::Idle;
            state.login = ChatGptLogin::Idle;
            changed
        };
        if changed {
            self.notify();
        }
    }
}
