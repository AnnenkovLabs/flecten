//! Hands chosen skills to a session, and hands them again when compaction removed them.

use fl_events::Message;
use fl_ports::SkillDelivery;
use futures_util::future::join_all;

use crate::activation::{CachedActivation, delivered_activation};
use crate::delivery::{ReadySkill, delivery_reference, render_skill_delivery};
use crate::load::load_skill;
use crate::scout::SkillPick;
use crate::selector::Inner;

impl Inner {
    /// Delivered skills stay in force until released, even when compaction removed their text.
    pub(crate) fn lost(&self, session_id: &str, history: &[Message]) -> Vec<SkillPick> {
        let present: Vec<&str> = history
            .iter()
            .filter_map(Message::as_user)
            .flat_map(|message| message.skill_references.iter().flatten())
            .map(|reference| reference.name.as_str())
            .collect();
        self.activations
            .of(session_id)
            .into_iter()
            .filter(|entry| entry.delivered && !present.contains(&entry.data.name.as_str()))
            .map(|entry| SkillPick {
                name: entry.data.name,
                reason: "Still active for this task.".into(),
            })
            .collect()
    }

    /// A skill the model loaded stays active, with its limits, when compaction removed the result
    /// that held its text. Its revision goes, so that asking for it again gives the text.
    pub(crate) fn forget_cut(&self, session_id: &str, history: &[Message]) {
        for entry in self.activations.of(session_id) {
            let Some(call_id) = &entry.call_id else {
                continue;
            };
            let kept = history
                .iter()
                .filter_map(Message::as_tool)
                .any(|result| *result.tool_call_id == **call_id);
            if !kept {
                let forgotten = CachedActivation {
                    revision: String::new(),
                    call_id: None,
                    ..entry
                };
                self.activations.activate(session_id, forgotten);
            }
        }
    }

    fn release(&self, session_id: &str, name: &str) {
        let delivered = self.activations.get(session_id, name);
        if delivered.is_some_and(|entry| entry.delivered) {
            self.activations.release(session_id, name);
        }
    }

    pub(crate) async fn deliver(
        &self,
        session_id: &str,
        picks: Vec<SkillPick>,
        max_tokens: usize,
        delivered: bool,
    ) -> Option<SkillDelivery> {
        let skills = self.deps.skills();
        let loaded = join_all(picks.into_iter().map(|pick| {
            let skill = skills.iter().find(|skill| skill.name == pick.name);
            let loading = skill.map(load_skill);
            async move {
                let loaded = match loading {
                    Some(loading) => loading.await.ok(),
                    None => None,
                };
                (pick, loaded)
            }
        }))
        .await;
        let mut ready = Vec::new();
        for (pick, loaded) in loaded {
            match loaded {
                Some(loaded) => ready.push(ReadySkill { pick, loaded }),
                None => self.release(session_id, &pick.name),
            }
        }
        let rendered = render_skill_delivery(ready, max_tokens);
        for skill in &rendered.too_large {
            self.release(session_id, &skill.pick.name);
        }
        let text = rendered.text?;
        let references: Vec<_> = rendered
            .included
            .iter()
            .map(|entry| delivery_reference(&entry.loaded))
            .collect();
        for reference in &references {
            let activation = delivered_activation(reference, delivered);
            self.activations.activate(session_id, activation);
        }
        Some(SkillDelivery { text, references })
    }
}
