//! The `ide.terminal` actions.

use super::*;

impl Inner {
    pub(super) async fn command(
        self: Arc<Self>,
        command: IdeTerminalInput,
    ) -> Result<IdeTerminalResponse> {
        let cursor = command.cursor;
        let empty = |inner: &Self| {
            let profiles = inner.profiles();
            let tabs = inner.state().infos();
            empty_reply(tabs, profiles)
        };
        Ok(match command.action {
            IdeTerminalAction::List => {
                let (mut reply, pids) = {
                    let reply = empty(&self);
                    let state = self.state();
                    let pids: Vec<(String, Option<u32>)> = state
                        .tabs
                        .values()
                        .map(|tab| {
                            let pid = tab.session.as_ref().and_then(|session| session.pid());
                            (tab.id.clone(), pid)
                        })
                        .collect();
                    (reply, pids)
                };
                reply.running = !pids.is_empty();
                for tab in reply.tabs.iter_mut().flatten() {
                    let pid = pids.iter().find(|(id, _)| *id == tab.id);
                    tab.busy = pid.and_then(|(_, pid)| *pid).and_then(program_running);
                }
                reply
            }
            IdeTerminalAction::Create => {
                let id = self.create(&command, None)?;
                if command.agent == Some(true)
                    && let Some(tab) = self.state().tabs.get_mut(&id)
                {
                    tab.opened_by_agent = true;
                }
                self.emit_tabs();
                self.reply(&id, 0, true)
            }
            IdeTerminalAction::Rename => {
                let Some(id) = self.resolve(&command, false)? else {
                    return Ok(empty(&self));
                };
                if let Some(title) = title_of(command.title.as_deref()) {
                    if let Some(tab) = self.state().tabs.get_mut(&id) {
                        tab.title = title;
                        tab.custom_title = true;
                    }
                    self.emit_tabs();
                }
                self.reply(&id, cursor, false)
            }
            IdeTerminalAction::Close => {
                let Some(id) = self.resolve(&command, false)? else {
                    return Ok(empty(&self));
                };
                let Some(mut tab) = self.state().tabs.shift_remove(&id) else {
                    return Ok(empty(&self));
                };
                tab.detach();
                if tab.owner == TerminalOwner::User {
                    self.manager.close(&tab.pty_id).await;
                } else if let Some(close) = &tab.close_owner {
                    close().await?;
                }
                self.emit_tabs();
                let mut reply = empty(&self);
                reply.epoch = tab.epoch;
                reply
            }
            IdeTerminalAction::Restart => {
                let id = command.id.as_deref().unwrap_or(DEFAULT_ID).to_owned();
                let agent = self
                    .state()
                    .tabs
                    .get(&id)
                    .is_some_and(|tab| tab.owner == TerminalOwner::Agent);
                if agent {
                    return Ok(self.reply(&id, cursor, true));
                }
                let id = self.restart(&command, &id).await?;
                self.emit_tabs();
                self.reply(&id, 0, true)
            }
            IdeTerminalAction::Stop => {
                let Some(id) = self.resolve(&command, false)? else {
                    return Ok(empty(&self));
                };
                let user = {
                    let state = self.state();
                    let Some(tab) = state.tabs.get(&id) else {
                        return Ok(empty_reply(state.infos(), Vec::new()));
                    };
                    if tab.owner == TerminalOwner::User {
                        Some(tab.pty_id.clone())
                    } else {
                        if let Some(session) = &tab.session {
                            session.kill(KillSignal::Terminate);
                        }
                        None
                    }
                };
                if let Some(pty_id) = user {
                    self.manager.close(&pty_id).await;
                    if let Some(tab) = self.state().tabs.get_mut(&id) {
                        tab.detach();
                        tab.running = false;
                    }
                    self.emit_tabs();
                }
                self.reply(&id, cursor, false)
            }
            IdeTerminalAction::Write => {
                let Some(id) = self.resolve(&command, command.id.is_none())? else {
                    return Ok(empty(&self));
                };
                if let Some(data) = command.data.as_deref().filter(|data| !data.is_empty()) {
                    let session = self.state().tabs.get_mut(&id).and_then(|tab| {
                        tab.last_activity_at = now_ms();
                        tab.draft = leaves_draft(data, tab.draft);
                        tab.session.clone()
                    });
                    if let Some(session) = session {
                        session.write(data)?;
                    }
                }
                self.reply(&id, cursor, false)
            }
            IdeTerminalAction::Run => {
                let id = self.run_line(&command)?;
                self.reply(&id, cursor, false)
            }
            IdeTerminalAction::Resize => {
                let Some(id) = self.resolve(&command, false)? else {
                    return Ok(empty(&self));
                };
                let session = self.state().tabs.get_mut(&id).and_then(|tab| {
                    (tab.cols, tab.rows) = (command.cols, command.rows);
                    tab.session.clone()
                });
                if let Some(session) = session {
                    let size = |value: u32| u16::try_from(value).unwrap_or(u16::MAX);
                    session.resize(size(command.cols), size(command.rows))?;
                }
                self.reply(&id, cursor, false)
            }
            IdeTerminalAction::Read => {
                let Some(id) = self.resolve(&command, command.id.is_none())? else {
                    return Ok(empty(&self));
                };
                self.state().flush(&id);
                self.reply(&id, cursor, true)
            }
        })
    }
}
