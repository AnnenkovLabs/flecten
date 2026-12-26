//! The running side of Twin: agents that follow chats, and the places they may look at.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::hash::sha256_hex;
use fl_base::paths::{project_paths, session_paths};
use fl_base::{Abort, BoxFuture, Result, task};
use fl_exec::detect_sandbox;
use fl_proto_services::twin::{TwinDecision, TwinDelegateInput, TwinEntry, TwinUsage};

use crate::agents::TwinAgents;
use crate::answer::cleaned;
use crate::learn::Learned;
use crate::look::Look;
use crate::project::TwinOptions;
use crate::target::{TwinTarget, inner};
use crate::usage::together;
use crate::wake::{WakePlaces, wake_message};
use crate::workspace::{TwinWorkspace, WorkspaceOptions};

/// Limits the user already put on the agents of the project. Twin never gets more than they have.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TwinAccess {
    pub network: bool,
    pub denied_paths: Vec<PathBuf>,
    pub env_allowlist: Vec<String>,
}

/// Something that was paid for.
pub(crate) trait Paid {
    fn usage(&mut self) -> &mut TwinUsage;
}

impl Paid for TwinDecision {
    fn usage(&mut self) -> &mut TwinUsage {
        &mut self.usage
    }
}

impl Paid for Learned {
    fn usage(&mut self) -> &mut TwinUsage {
        &mut self.usage
    }
}

pub(crate) struct TwinWatch {
    options: Arc<TwinOptions>,
    agents: TwinAgents,
    /// The state folder of the project.
    folder: PathBuf,
    library: PathBuf,
}

impl TwinWatch {
    pub fn new(options: Arc<TwinOptions>, library: PathBuf) -> Self {
        let secrets = options.secrets.clone();
        Self {
            agents: TwinAgents::new(options.tools.clone(), options.parts.clone(), secrets),
            folder: project_paths(&options.cwd).flecten,
            library,
            options,
        }
    }

    /// Looks at a chat and says what the user would.
    pub async fn look(
        &self,
        input: TwinDelegateInput,
        entries: &[TwinEntry],
        signal: &Abort,
    ) -> Result<TwinDecision> {
        let chat = input.chat_id.as_deref().unwrap_or("unassigned");
        let desk = &sha256_hex(chat.as_bytes())[..24];
        let roots = vec![self.folder.clone(), self.library.clone()];
        let workspace = self.workspace(desk, roots, true).await?;
        let journal = match &input.chat_id {
            Some(chat) => Some(session_paths(&self.options.cwd, chat)?.events),
            None => None,
        };
        let places = WakePlaces {
            trajectory: journal.as_deref(),
            library: &self.library,
            desk: &workspace.desk,
            browser: workspace.has_browser(),
        };
        let message = wake_message(&input, entries, &places)?;
        let decision = self.with_fallback(signal, |target| {
            self.agents.look(Look {
                chat: chat.to_owned(),
                target,
                workspace: workspace.clone(),
                message: message.clone(),
                signal: signal.clone(),
            })
        });
        let decision = decision.await?;
        let known: HashSet<&str> = entries
            .iter()
            .map(|entry| entry.candidate.id.as_str())
            .collect();
        let secrets = (self.options.secrets)();
        let mut named = HashSet::new();
        let ids = decision.entry_ids.iter();
        let ids = ids.filter(|id| known.contains(id.as_str()) && named.insert(id.as_str()));
        Ok(TwinDecision {
            voice: cleaned(&decision.voice, &secrets),
            instructions: cleaned(&decision.instructions, &secrets),
            entry_ids: ids.cloned().collect(),
            ..decision
        })
    }

    /// The workspace of an import. Histories can hold anything, so who opens them stays offline.
    pub async fn learning(&self, sources: Vec<PathBuf>) -> Result<TwinWorkspace> {
        self.workspace("learning", sources, false).await
    }

    /// One broken provider must not switch Twin off: the model of the chat takes the same question.
    /// What the first try cost counts too.
    pub async fn with_fallback<T: Paid>(
        &self,
        signal: &Abort,
        run: impl Fn(TwinTarget) -> BoxFuture<'static, Result<T>>,
    ) -> Result<T> {
        let first = (self.options.target)(None);
        let name = first.clone();
        let error = match first {
            Ok(target) => match run(target).await {
                Ok(done) => return Ok(done),
                Err(error) => error,
            },
            Err(error) => error,
        };
        let is_other = |other: &TwinTarget| {
            name.as_ref()
                .map_or(true, |target| !target.is_same_model(other))
        };
        let other = Some(()).filter(|()| !signal.is_aborted());
        let other = other
            .and_then(|()| (self.options.fallback)())
            .filter(is_other);
        let Some(other) = other else {
            return Err(error);
        };
        let spent = inner(&error).map(|failure| failure.usage.clone());
        let Some(spent) = spent else {
            return run(other).await;
        };
        match run(other.clone()).await {
            Ok(mut done) => {
                let usage = std::mem::take(done.usage());
                *done.usage() = together(spent, usage);
                Ok(done)
            }
            Err(error) => {
                let usage = inner(&error).map(|failure| failure.usage.clone());
                let usage = usage.map_or(spent.clone(), |usage| together(spent, usage));
                Err(other.failure(error, usage, false))
            }
        }
    }

    pub fn agents(&self) -> TwinAgents {
        self.agents.clone()
    }

    async fn workspace(
        &self,
        name: &str,
        roots: Vec<PathBuf>,
        network: bool,
    ) -> Result<TwinWorkspace> {
        let access = (self.options.access)();
        // shortcut: notes outlive a deleted chat, remove the desk together with session retention.
        let desk: PathBuf = [&self.folder, Path::new("twin"), Path::new(name)]
            .iter()
            .collect();
        let cwd = self.options.cwd.clone();
        let open = move || {
            TwinWorkspace::open(WorkspaceOptions {
                cwd,
                desk,
                roots,
                network: network && access.network,
                denied: access.denied_paths,
                env_allowlist: access.env_allowlist,
                confinement: detect_sandbox().kind,
            })
        };
        task::blocking("open twin workspace", Box::new(open)).await
    }
}
