//! Rebuilds the active skills of a session from its journal.

use fl_events::Event;
use fl_events::event::EventKind;
use fl_proto::skills::{SkillReference, check_skill_references};
use serde::Deserialize;

use crate::activation::{
    CachedActivation, SkillActivationData, SkillActivations, delivered_activation,
};

/// The data of a `skill` result, as older versions wrote it too.
#[derive(Deserialize)]
#[serde(tag = "kind")]
enum ResultData {
    #[serde(rename = "skill")]
    Activation {
        #[serde(flatten)]
        data: SkillActivationData,
        #[serde(rename = "reused")]
        _reused: bool,
    },
    #[serde(rename = "skill-deactivate")]
    Deactivation { names: Vec<String>, all: bool },
    #[serde(rename = "skill-need")]
    Need { references: Vec<SkillReference> },
}

/// Restrictions survive reopening because skill activation and deactivation events are durable.
pub fn replay_skill_activations(
    session_id: &str,
    events: &[Event],
    activations: &SkillActivations,
) {
    for event in events {
        match &event.kind {
            EventKind::NoticeApplied(notice) => {
                for reference in notice.skill_references.iter().flatten() {
                    activations.activate(session_id, delivered_activation(reference, true));
                }
            }
            EventKind::ToolFinished { call, result } if call.name == "skill" && result.ok => {
                let data = result.data.clone();
                let Some(data) = data.and_then(|data| fl_base::json::from_value(data).ok()) else {
                    continue;
                };
                apply(session_id, data, activations);
            }
            _ => {}
        }
    }
}

fn apply(session_id: &str, data: ResultData, activations: &SkillActivations) {
    match data {
        ResultData::Deactivation { all: true, .. } => {
            activations.clear(session_id);
        }
        ResultData::Deactivation { names, .. } => {
            for name in names {
                activations.release(session_id, &name);
            }
        }
        ResultData::Need { mut references } => {
            if check_skill_references(&mut references, "references").is_ok() {
                for reference in &references {
                    activations.activate(session_id, delivered_activation(reference, false));
                }
            }
        }
        ResultData::Activation { data, .. } if !data.name.is_empty() => {
            // A reused entry of a delivered skill carries no limits of its own.
            activations.activate(
                session_id,
                CachedActivation {
                    revision: "replayed".into(),
                    delivered: false,
                    by_harness: false,
                    // The revision `replayed` already gives the text again when asked.
                    call_id: None,
                    data,
                },
            );
        }
        ResultData::Activation { .. } => {}
    }
}
