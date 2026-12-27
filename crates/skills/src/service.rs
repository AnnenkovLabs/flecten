//! Background choice of skills and the metadata that makes the choice accurate, wired together.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use fl_base::{BoxFuture, Result, task};
use fl_config::HarnessConfig;
use fl_events::Event;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, ToolSafety};
use fl_events::event::{EventKind, UsagePurpose};
use fl_events::usage::Usage;
use fl_ports::{ModelSelection, PermissionEngine, SessionLogs, SkillCardStorage};
use fl_proto::model_choice::ModelChoice;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::skills::SkillCard;
use serde_json::json;

use crate::activation::SkillActivations;
use crate::cards::{CardTarget, CardsDeps, SkillCards, cards_for};
use crate::inference::SkillModel;
use crate::schema::Skill;
use crate::selector::{ScoutDeps, SkillScout};
use crate::tool::SkillFinder;

/// What the app provides to the skills of a workspace.
pub trait SkillAccess: Send + Sync {
    fn config(&self) -> Arc<HarnessConfig>;
    /// Every installed skill.
    fn skills(&self) -> Arc<Vec<Skill>>;
    fn permissions(&self) -> Arc<dyn PermissionEngine>;
    /// A provider without failover for `config`, with `choice` checked and put in place.
    fn model(&self, config: &HarnessConfig, choice: Option<&ModelChoice>) -> Result<SkillModel>;
    /// Values that never reach a model.
    fn secrets(&self, config: &HarnessConfig) -> Vec<String>;
    fn publish(&self, event: Event);
}

/// The ports of a workspace that the skills use.
pub struct SkillServicePorts {
    pub cwd: PathBuf,
    pub access: Arc<dyn SkillAccess>,
    pub models: Arc<dyn ModelSelection>,
    pub logs: Arc<dyn SessionLogs>,
    pub cards: Arc<dyn SkillCardStorage>,
    pub activations: SkillActivations,
}

struct Wired {
    cwd: PathBuf,
    access: Arc<dyn SkillAccess>,
    models: Arc<dyn ModelSelection>,
    logs: Arc<dyn SessionLogs>,
    store: Arc<dyn SkillCardStorage>,
}

impl Wired {
    /// The skills that are chosen and described on their own.
    fn offered(&self) -> Arc<Vec<Skill>> {
        let skills = self.access.skills();
        let offered = skills.iter().filter(|skill| skill.offered_to_model());
        Arc::new(offered.cloned().collect())
    }

    fn scout_on(&self) -> bool {
        let config = self.access.config();
        config
            .skills
            .scout
            .as_ref()
            .is_none_or(|scout| scout.enabled)
    }
}

impl CardsDeps for Wired {
    fn enabled(&self) -> bool {
        self.scout_on()
    }

    fn skills(&self) -> Arc<Vec<Skill>> {
        self.offered()
    }

    fn target(&self, choice: &ModelChoice) -> Result<CardTarget> {
        self.access.model(&self.access.config(), Some(choice))
    }
}

impl ScoutDeps for Wired {
    fn enabled(&self) -> bool {
        self.scout_on()
    }

    fn skills(&self) -> Arc<Vec<Skill>> {
        self.offered()
    }

    fn cards<'a>(&'a self, skills: &'a [Skill]) -> BoxFuture<'a, HashMap<String, SkillCard>> {
        Box::pin(cards_for(skills, self.store.as_ref()))
    }

    fn target(&self, session_id: &str) -> Option<SkillModel> {
        let chat = self.models.config(Some(session_id));
        let chosen = chat.skills.scout.as_ref().and_then(|s| s.model.as_ref());
        if let Some(chosen) = chosen {
            return self.access.model(&chat, Some(chosen)).ok();
        }
        // The role that answers first is the fast one; its choice should not wait for long reasoning.
        let talker = self
            .models
            .conversation(Some(session_id))
            .then(|| chat.conversation.talker.as_ref())
            .flatten();
        let mut model = self.access.model(&chat, talker).ok()?;
        let effort = talker.and_then(|talker| talker.reasoning);
        model.reasoning = Some(effort.unwrap_or(ReasoningEffort::None));
        Some(model)
    }

    fn permitted(&self, skill: &Skill, session_id: &str) -> bool {
        let mut request = PermissionRequest::new(
            PermissionAction::Skill,
            "skill",
            &self.cwd.to_string_lossy(),
        );
        request.session_id = Some(session_id.to_owned());
        request.args = json!({ "name": skill.name }).as_object().cloned();
        request.safety = Some(ToolSafety::Bounded);
        let decision = self.access.permissions().check(&request);
        matches!(
            decision.policy,
            PermissionPolicy::Allow | PermissionPolicy::Auto
        ) && !decision.human_only
    }

    fn events<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, Result<Vec<Event>>> {
        Box::pin(async move {
            let events = self.logs.read(session_id).await?;
            Ok(events.into_iter().map(|timed| timed.event).collect())
        })
    }

    fn account(&self, session_id: &str, target: &SkillModel, usage: Usage, duration_ms: f64) {
        let event = Event::new(
            session_id,
            EventKind::Usage {
                usage,
                purpose: Some(UsagePurpose::SmallTasks),
                provider: Some(target.provider_id.clone()),
                model: Some(target.model.clone()),
                duration_ms: Some(duration_ms),
            },
        );
        let (logs, stored) = (self.logs.clone(), event.clone());
        task::spawn(
            "skill usage",
            Box::pin(async move {
                let _ = logs.persist(stored).await;
            }),
        );
        self.access.publish(event);
    }

    fn secrets(&self) -> Vec<String> {
        self.access.secrets(&self.access.config())
    }
}

/// The skills of a workspace that work on their own: the choice and the cards.
#[derive(Clone)]
pub struct SkillService {
    pub cards: SkillCards,
    pub scout: Arc<SkillScout>,
}

impl SkillService {
    pub fn new(ports: SkillServicePorts) -> Self {
        let wired = Arc::new(Wired {
            cwd: ports.cwd,
            access: ports.access,
            models: ports.models,
            logs: ports.logs,
            store: ports.cards.clone(),
        });
        Self {
            cards: SkillCards::new(wired.clone(), ports.cards),
            scout: Arc::new(SkillScout::new(wired, ports.activations)),
        }
    }

    /// The search behind `skill({ need })`.
    pub fn finder(&self) -> SkillFinder {
        let scout = self.scout.clone();
        Arc::new(move |session, need, signal| {
            let scout = scout.clone();
            Box::pin(async move { scout.find(&session, &need, signal).await })
        })
    }

    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        let (scout, cards) = (self.scout.dispose(), self.cards.dispose());
        Box::pin(async move {
            futures_util::future::join(scout, cards).await;
        })
    }
}
