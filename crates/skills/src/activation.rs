//! Which skills are active in which session.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_proto::skills::{SkillReference, SkillTrust};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::schema::Skill;

/// An active skill as the journal of a tool result keeps it (without `kind` and `reused`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillActivationData {
    pub name: String,
    pub directory: String,
    pub resources: Vec<String>,
    pub trust: SkillTrust,
    pub allowed_tools: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl SkillActivationData {
    pub(crate) fn of(skill: &Skill, resources: Vec<String>) -> Self {
        Self {
            name: skill.name.clone(),
            directory: skill.directory.clone(),
            resources,
            trust: skill.trust,
            allowed_tools: skill.allowed().to_vec(),
            version: skill.version.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CachedActivation {
    pub revision: String,
    /// Added by the harness as a message, which it restores when compaction removes it.
    pub delivered: bool,
    /// The model did not ask for it, so it sets no tool limit and a later request activates it.
    pub by_harness: bool,
    /// The call of the `skill` tool whose result holds the text, when the model asked for it.
    pub call_id: Option<Arc<str>>,
    pub data: SkillActivationData,
}

/// The model did not choose the skill's tool limits, so a delivered skill does not impose them.
pub fn delivered_activation(reference: &SkillReference, delivered: bool) -> CachedActivation {
    CachedActivation {
        revision: reference.revision.clone(),
        delivered,
        by_harness: true,
        call_id: None,
        data: SkillActivationData {
            name: reference.name.clone(),
            directory: reference.directory.clone(),
            resources: reference.resources.clone(),
            trust: reference.trust,
            allowed_tools: Vec::new(),
            version: reference.version.clone(),
        },
    }
}

type Sessions = IndexMap<String, IndexMap<String, CachedActivation>>;

/// The active skills of every session, in the order of their activation. Clones share them.
#[derive(Debug, Clone, Default)]
pub struct SkillActivations(Arc<Mutex<Sessions>>);

impl SkillActivations {
    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The active skills of a session.
    pub fn of(&self, session_id: &str) -> Vec<CachedActivation> {
        let sessions = self.sessions();
        sessions
            .get(session_id)
            .map_or_else(Vec::new, |active| active.values().cloned().collect())
    }

    pub fn get(&self, session_id: &str, name: &str) -> Option<CachedActivation> {
        self.sessions().get(session_id)?.get(name).cloned()
    }

    pub fn names(&self, session_id: &str) -> Vec<String> {
        let sessions = self.sessions();
        sessions
            .get(session_id)
            .map_or_else(Vec::new, |active| active.keys().cloned().collect())
    }

    /// Adds a skill or replaces the entry of the same name.
    pub fn activate(&self, session_id: &str, activation: CachedActivation) {
        let mut sessions = self.sessions();
        let session = sessions.entry(session_id.to_owned()).or_default();
        session.insert(activation.data.name.clone(), activation);
    }

    /// Releases one skill; false when it was not active.
    pub fn release(&self, session_id: &str, name: &str) -> bool {
        let mut sessions = self.sessions();
        let Some(session) = sessions.get_mut(session_id) else {
            return false;
        };
        let removed = session.shift_remove(name).is_some();
        if session.is_empty() {
            sessions.shift_remove(session_id);
        }
        removed
    }

    /// Releases every skill of a session and says which there were.
    pub fn clear(&self, session_id: &str) -> Vec<String> {
        let removed = self.sessions().shift_remove(session_id);
        removed.map_or_else(Vec::new, |active| active.into_keys().collect())
    }
}
