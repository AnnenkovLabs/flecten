//! One agent per watched chat. It keeps its context between looks and ends with the chat.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::hash::new_id;
use fl_base::paths::canonical_or_resolved;
use fl_base::{BoxFuture, Error, KeyedSerializer, Result, task};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::{ResponseFormat, SessionHandle, SessionOptions};
use fl_proto_services::twin::TwinDecision;
use fl_session::{SessionParts, create_session};
use fl_tools_session::{Registry, RegistryOptions};

use crate::look::Look;
use crate::media::media_store;
use crate::target::TwinTarget;
use crate::tools::TwinToolSet;
use crate::workspace::TwinWorkspace;

/// Reads the credentials in force now.
pub(crate) type Secrets = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// The session that follows one chat.
pub(crate) struct Agent {
    pub handle: Arc<dyn SessionHandle>,
    pub session_id: String,
    model: [Option<String>; 4],
    workspace: TwinWorkspace,
}

struct Inner {
    tools: TwinToolSet,
    parts: SessionParts,
    secrets: Secrets,
    /// `None` once disposed.
    agents: Mutex<Option<HashMap<String, Arc<Agent>>>>,
    /// Looks at one chat never overlap: the next waits until the last has really stopped.
    looks: KeyedSerializer,
}

/// The agents that follow chats.
#[derive(Clone)]
pub(crate) struct TwinAgents(Arc<Inner>);

fn model_key(target: &TwinTarget) -> [Option<String>; 4] {
    let model = &target.model;
    [
        Some(model.provider_id.clone()),
        Some(model.model.clone()),
        model.variant.clone(),
        model.reasoning.map(|effort| effort.as_str().to_owned()),
    ]
}

/// Nobody is there to answer a question, so nothing asks. What Twin can touch is decided by its
/// tools and the sandbox around them, not by approvals.
fn confined_permissions() -> RuleEngine {
    use PermissionAction::{ExternalPath, Network, Read, Shell};
    let allow = |action| PermissionRule::new(action, PermissionPolicy::Allow);
    let options = RuleEngineOptions {
        rules: [Read, Shell, Network, ExternalPath].map(allow).to_vec(),
        destructive: Some(PermissionPolicy::Allow),
        ..RuleEngineOptions::default()
    };
    RuleEngine::new(options, None, None)
}

pub(crate) fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl TwinAgents {
    pub fn new(tools: TwinToolSet, parts: SessionParts, secrets: Secrets) -> Self {
        Self(Arc::new(Inner {
            tools,
            parts,
            secrets,
            agents: Mutex::new(Some(HashMap::new())),
            looks: KeyedSerializer::new(),
        }))
    }

    /// Wakes the agent of a chat and gives what the user would say. An error has a `TwinFailure`
    /// with what the look cost.
    pub fn look(&self, look: Look) -> BoxFuture<'static, Result<TwinDecision>> {
        let agents = self.clone();
        let turn = self.0.looks.turn(&look.chat, &look.signal);
        Box::pin(async move {
            let turn = turn.await?;
            // On its own, so that the next look waits even when nobody waits for this one.
            let work = async move {
                let _turn = turn;
                agents.follow(look).await
            };
            task::detached("twin look", Box::pin(work)).await
        })
    }

    async fn follow(&self, look: Look) -> Result<TwinDecision> {
        look.signal.check()?;
        let agent = self.agent(&look).await?;
        let decision = look.ask(&agent).await;
        if decision.is_err() && !look.signal.is_aborted() {
            // A context that broke once would break every later look the same way.
            self.close(&look.chat).await;
        }
        decision
    }

    /// Ends the agent of a chat.
    pub async fn close(&self, chat: &str) {
        let agent = lock(&self.0.agents)
            .as_mut()
            .and_then(|agents| agents.remove(chat));
        if let Some(agent) = agent {
            end(&agent).await;
        }
    }

    pub async fn dispose(&self) {
        let agents = lock(&self.0.agents).take().unwrap_or_default();
        futures_util::future::join_all(agents.values().map(|agent| end(agent))).await;
    }

    /// The agent of the chat, or a new one when the model or the limits changed.
    async fn agent(&self, look: &Look) -> Result<Arc<Agent>> {
        let model = model_key(&look.target);
        let current = lock(&self.0.agents)
            .as_ref()
            .and_then(|all| all.get(&look.chat).cloned());
        if let Some(agent) = current {
            if agent.model == model && agent.workspace == look.workspace {
                return Ok(agent);
            }
            self.close(&look.chat).await;
        }
        let agent = Arc::new(Agent {
            handle: self.session(look)?,
            session_id: new_id("s"),
            model,
            workspace: look.workspace.clone(),
        });
        let is_kept = lock(&self.0.agents)
            .as_mut()
            .map(|agents| agents.insert(look.chat.clone(), agent.clone()))
            .is_some();
        if !is_kept {
            end(&agent).await;
            return Err(Error::cancelled());
        }
        Ok(agent)
    }

    fn session(&self, look: &Look) -> Result<Arc<dyn SessionHandle>> {
        let Look {
            target, workspace, ..
        } = look;
        let tools = self.0.tools.confined(workspace);
        let mut options = SessionOptions::bare(
            &workspace.cwd,
            target.model.provider.clone(),
            Registry::new(tools, RegistryOptions::new(target.limits)),
            fl_base::prompt!("twin-delegate.md").into(),
            target.limits,
        );
        target.model.clone().apply(&mut options);
        let logs = workspace.desk.join("logs");
        options.log_dir = Arc::new(move |_| logs.clone());
        options.run_loop = target.run_loop;
        options.terminal = target.terminal.clone();
        options.response_format = Some(ResponseFormat::Structured);
        options.permissions = Some(Arc::new(confined_permissions()));
        options.approval_timeout = Some(Duration::ZERO);
        options.permission_actor = Some("twin".to_owned());
        options.secrets = Some(self.0.secrets.clone());
        let (save, load) = media_store();
        options.save_media = Some(save);
        options.load_media = Some(load);
        create_session(options, &[], self.0.parts.clone())
    }
}

async fn end(agent: &Agent) {
    agent.handle.dispose().await;
    // Notes stay on the desk; what commands left behind does not.
    let scratch = canonical_or_resolved(&agent.workspace.scratch());
    let _ = tokio::fs::remove_dir_all(scratch).await;
}
