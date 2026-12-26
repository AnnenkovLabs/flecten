//! Giving a tab another shell, the terminal of an agent, or a line typed by an agent.

use super::*;

impl Inner {
    pub(super) fn attach(self: &Arc<Self>, agent: AgentShell, secrets: &[String]) {
        let AgentShell {
            session_id,
            role,
            pty_id,
            title,
            session,
            close,
        } = agent;
        let id = agent_tab_id(&session_id, &pty_id);
        let snapshot = session.snapshot();
        let shell = session.shell_path();
        let shell = if shell.is_empty() {
            let configured = (self.settings)().shell;
            if configured.is_empty() {
                detect_default_user_shell(None)
            } else {
                configured
            }
        } else {
            shell.to_owned()
        };
        let title = title_of(title.as_deref());
        let mut redactor = RedactionStream::new(secrets);
        let mut tab = Tab::new(id.clone(), pty_id.clone(), TerminalOwner::Agent);
        if !snapshot.output.is_empty() {
            tab.buffer.push(&redactor.push(&snapshot.output));
        }
        tab.session_id = Some(session_id);
        tab.role = role.map(role_of);
        tab.shell = shell;
        tab.cwd = snapshot.cwd;
        tab.cols = snapshot.cols.into();
        tab.rows = snapshot.rows.into();
        tab.running = snapshot.running;
        tab.exit_code = snapshot.exit_code.map(i64::from);
        tab.signal = snapshot.signal;
        tab.close_owner = Some(close);
        tab.redactor = Some(redactor);
        {
            let mut state = self.state();
            let existing = state.tabs.shift_remove(&id);
            tab.custom_title = title.is_some();
            tab.title = title.unwrap_or(pty_id);
            if let Some(existing) = existing {
                if !tab.custom_title && existing.custom_title {
                    tab.title = existing.title;
                    tab.custom_title = true;
                }
                tab.created_at = existing.created_at;
                tab.epoch = existing.epoch + 1;
            }
            state.tabs.insert(id.clone(), tab);
        }
        self.bind(&id, &session);
        self.emit_tabs();
    }

    /// Types one line for an agent, only where nothing of the person's can be disturbed.
    pub(super) fn run_line(&self, command: &IdeTerminalInput) -> Result<String> {
        let refuse = |why: &str| {
            Err(Error::invalid(format!(
                "{why} Leave out tab to run in a new one."
            )))
        };
        let id = command.id.as_deref().unwrap_or(DEFAULT_ID);
        let mut state = self.state();
        let Some(tab) = state.tabs.get_mut(id) else {
            return refuse("That terminal tab does not exist.");
        };
        if !tab.opened_by_agent {
            return refuse("That tab was not opened by user_terminal_run.");
        }
        let Some(session) = tab
            .session
            .clone()
            .filter(|session| session.snapshot().running)
        else {
            return refuse("The shell of that tab has ended.");
        };
        if tab.draft {
            return refuse("Someone has typed text in that tab and not sent it.");
        }
        if session.pid().and_then(program_running) != Some(false) {
            return refuse("A program is running in that tab, or that cannot be ruled out.");
        }
        tab.last_activity_at = now_ms();
        session.write(&format!(
            "{}\r",
            command.data.as_deref().unwrap_or_default()
        ))?;
        Ok(id.to_owned())
    }

    pub(super) async fn restart(
        self: &Arc<Self>,
        command: &IdeTerminalInput,
        id: &str,
    ) -> Result<String> {
        let existing = {
            let mut state = self.state();
            state.tabs.get_mut(id).map(|tab| {
                tab.detach();
                (
                    tab.pty_id.clone(),
                    tab.shell.clone(),
                    tab.cwd.clone(),
                    (tab.cols, tab.rows),
                    (tab.title.clone(), tab.custom_title),
                    (tab.created_at, tab.epoch),
                )
            })
        };
        if let Some((pty_id, ..)) = &existing {
            self.manager.close(pty_id).await;
        }
        let shell = command
            .shell
            .clone()
            .or_else(|| existing.as_ref().map(|old| old.1.clone()))
            .unwrap_or_else(|| detect_default_user_shell(Some(&(self.settings)().shell)));
        let cwd = command
            .cwd
            .clone()
            .or_else(|| existing.as_ref().map(|old| old.2.clone()))
            .map_or_else(|| self.cwd.clone(), PathBuf::from);
        let mut tab = Tab::new(id.to_owned(), id.to_owned(), TerminalOwner::User);
        (tab.cols, tab.rows) = (command.cols, command.rows);
        tab.epoch = 1;
        if let Some((.., size, title, (created_at, epoch))) = existing {
            (tab.cols, tab.rows) = size;
            (tab.title, tab.custom_title) = title;
            tab.created_at = created_at;
            tab.epoch = epoch + 1;
        }
        self.open_tab(tab, &cwd, &shell, title_of(command.title.as_deref()))
    }
}
