//! Starts a chat that another one leads.

use std::path::Path;
use std::sync::Arc;

use fl_base::{Abort, Error, Result, hash::new_id, prompt, utf16};
use fl_config::{parse_address, reasoning_levels};
use fl_events::command::RunCommand;
use fl_events::context_reference::{ContextKind, ContextReference};
use fl_exec::sandbox::{
    NewSandbox, SandboxOwner, SandboxOwnerKind, SandboxRecord, codes, locate_repo,
};
use fl_proto::actor::Actor;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto_services::chats::{LedAccess, StartedBy};

use super::deps::ChatDeps;
use super::links::{AwayLeader, ChatLink, ChatLinks};
use super::report::sandbox_of;
use crate::models::{checked_choice, select_model};
use crate::started::start_run;

/// A chat that leads.
pub(crate) struct Leader {
    pub(crate) id: String,
    pub(crate) title: String,
}

/// What a leading chat asks for.
pub(crate) struct NewChat {
    pub(crate) title: String,
    pub(crate) brief: String,
    pub(crate) model: String,
    pub(crate) reasoning: Option<ReasoningEffort>,
    pub(crate) sandbox: bool,
}

/// A chat whose leader lives on another computer.
pub(crate) struct Away {
    pub(crate) id: String,
    pub(crate) access: LedAccess,
    pub(crate) computer: String,
}

pub(crate) struct StartedChat {
    pub(crate) id: String,
    pub(crate) sandbox: Option<SandboxRecord>,
    /// The sandbox of the leader, which that of the chat was cut from.
    pub(crate) from_leader: Option<SandboxRecord>,
}

/// What the leading chat's words come with: who wrote them.
pub(crate) fn origin_context(leader: &str, title: &str) -> ContextReference {
    ContextReference {
        kind: ContextKind::Task,
        source: leader.to_owned(),
        label: utf16::head(title, 512).to_owned(),
        text: prompt!("chats/origin.md", trim).to_string(),
    }
}

/// Whether the folder is in a repository, and whether that has a commit to cut a sandbox from.
pub(crate) async fn repository_state(cwd: &Path) -> Result<(bool, bool)> {
    match locate_repo(cwd).await {
        Ok(_) => Ok((true, true)),
        Err(error) if error.code == codes::NO_COMMITS => Ok((true, false)),
        Err(error) if error.code == codes::NOT_A_REPOSITORY => Ok((false, false)),
        Err(error) => Err(error),
    }
}

fn check_reasoning(deps: &ChatDeps, chat: &NewChat) -> Result<()> {
    let Some(reasoning) = chat.reasoning else {
        return Ok(());
    };
    let config = (deps.config)();
    let definition = parse_address(&config, &chat.model)
        .and_then(|(provider, model)| config.providers.get(provider)?.models.get(model));
    let levels = reasoning_levels(definition);
    if levels.contains(&reasoning) {
        return Ok(());
    }
    let valid: Vec<&str> = levels.iter().map(|level| level.as_str()).collect();
    let valid = if valid.is_empty() {
        "none".to_owned()
    } else {
        valid.join(", ")
    };
    Err(Error::invalid(format!(
        "reasoning {} is not supported by {}. Valid levels: {valid}.",
        reasoning.as_str(),
        chat.model
    )))
}

/// Starts the chat and resolves once it works. Nothing of a start that failed stays.
pub(crate) async fn start_chat(
    deps: &ChatDeps,
    links: &ChatLinks,
    leader: &Leader,
    chat: NewChat,
    signal: &Abort,
    away: Option<Away>,
) -> Result<StartedChat> {
    checked_choice(&(deps.config)(), &chat.model, chat.reasoning)?;
    check_reasoning(deps, &chat)?;
    let id = away
        .as_ref()
        .map_or_else(|| new_id("s"), |away| away.id.clone());
    let own = sandbox_of(&deps.cwd, &leader.id);
    // A sandboxed leader never writes into the user's checkout, and neither may its chats.
    // A chat from elsewhere always has its own copy: the one its code landed in, or a new one.
    let landed = away
        .as_ref()
        .and_then(|away| sandbox_of(&deps.cwd, &away.id));
    let copy = match &away {
        Some(_) => landed.is_none() && repository_state(&deps.cwd).await?.1,
        None => chat.sandbox || own.is_some(),
    };
    let sandbox = if copy {
        let (kind, label) = (SandboxOwnerKind::Chat, chat.title.clone());
        let owner = SandboxOwner {
            kind,
            label,
            session_id: Some(id.clone()),
        };
        let mut new = NewSandbox::new(owner);
        new.base = own.as_ref().map(|own| own.branch.clone());
        Some(deps.sandboxes().create(new).await?.record)
    } else {
        landed
    };
    let start = Start {
        deps,
        links,
        leader,
        chat: &chat,
        id: &id,
        sandbox: sandbox.as_ref(),
    };
    if let Err(error) = start.begin(signal, away).await {
        start.discard().await;
        if error.code == fl_ports::codes::TASK_LIMIT {
            let message = &error.message;
            let text = format!("{message} The chat can be started when another one finishes.");
            return Err(Error::new(error.code, text));
        }
        return Err(error);
    }
    // The log must hold the start before the title can be attached to it.
    deps.pool.flush(Some(id.clone())).await?;
    deps.names.rename(&id, &chat.title).await?;
    Ok(StartedChat {
        id,
        sandbox,
        from_leader: own,
    })
}

struct Start<'a> {
    deps: &'a ChatDeps,
    links: &'a ChatLinks,
    leader: &'a Leader,
    chat: &'a NewChat,
    id: &'a str,
    sandbox: Option<&'a SandboxRecord>,
}

impl Start<'_> {
    async fn begin(&self, signal: &Abort, away: Option<Away>) -> Result<()> {
        let Self {
            deps,
            leader,
            chat,
            id,
            ..
        } = self;
        let choice = checked_choice(&(deps.config)(), &chat.model, chat.reasoning)?;
        select_model(&*deps.models, &*deps.pool, id, choice).await?;
        deps.models.direct(id);
        let mut link = ChatLink::new(id, &leader.id, &chat.title);
        link.model = Some(chat.model.clone());
        link.sandbox_id = self.sandbox.map(|sandbox| sandbox.id.clone());
        link.started = true;
        link.access = away.as_ref().map(|away| away.access.clone());
        link.away = away.as_ref().map(|away| AwayLeader {
            computer: away.computer.clone(),
        });
        self.links.put(link).await?;
        if let Some(away) = away {
            deps.caps.set(id, away.access);
        }
        signal.check()?;
        let run = RunCommand {
            prompt: chat.brief.clone(),
            actor: Some(Actor::Agent),
            orchestrator: Some(leader.id.clone()),
            started_by: Some(StartedBy {
                chat: leader.id.clone(),
                model: chat.model.clone(),
            }),
            contexts: Some(vec![origin_context(&leader.id, &leader.title)]),
            ..RunCommand::default()
        };
        start_run(Arc::clone(&deps.pool), id, run).await
    }

    /// Takes back all that was made. What cannot be removed does not hide why the start failed.
    async fn discard(&self) {
        let Self { deps, id, .. } = self;
        let _ = self.links.forget(id).await;
        let _ = deps.pool.close((*id).to_owned()).await;
        let _ = deps.logs.close(id).await;
        let _ = deps.logs.delete(id).await;
        if let Some(sandbox) = self.sandbox {
            let _ = deps.sandboxes().remove(&sandbox.id, true).await;
        }
    }
}
