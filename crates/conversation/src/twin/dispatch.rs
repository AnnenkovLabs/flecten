//! The words of Twin and the way they reach the agent.

use fl_base::strings::trim;
use fl_events::Command;
use fl_events::command::{QueueAdd, RunCommand};
use fl_events::queue::QueueItemMode;
use fl_proto::actor::Actor;
use fl_proto_services::twin::{TwinDecision, TwinEmotion, TwinPhase};
use fl_proto_services::twin_activity::{TwinActivity, TwinActivityState};

/// Whether a tool only looks, so that a step of it changes nothing Twin could judge.
pub(super) fn is_passive(tool: &str) -> bool {
    matches!(
        tool,
        "read" | "glob" | "grep" | "lsp" | "todo" | "memory" | "skill" | "web_search" | "web_fetch"
    )
}

/// Whether a tool steers the work or reports on it, but is not the work.
pub(super) fn is_control(tool: &str) -> bool {
    matches!(tool, "worker" | "done" | "criterion" | "ask_talker")
}

/// What Twin says as one message.
pub(super) fn message_of(decision: &TwinDecision) -> String {
    let voice = trim(&decision.voice);
    let instructions = trim(&decision.instructions);
    if instructions.is_empty() || voice.contains(instructions) {
        return voice.to_owned();
    }
    format!("{voice}\n\n{instructions}")
}

/// The result as it stands in the chat: the summary and the last answer, without a repetition.
pub(super) fn result_text(summary: &str, reply: &str) -> String {
    let (summary, reply) = (trim(summary), trim(reply));
    if reply.is_empty() || summary.contains(reply) {
        summary.to_owned()
    } else if reply.contains(summary) {
        reply.to_owned()
    } else {
        format!("{summary}\n\n{reply}")
    }
}

/// An activity without words.
pub(super) fn activity(
    phase: TwinPhase,
    state: TwinActivityState,
    corrections: u32,
) -> TwinActivity {
    TwinActivity {
        task_id: None,
        phase,
        state,
        emotion: TwinEmotion::Calm,
        voice: String::new(),
        instructions: String::new(),
        entry_ids: Vec::new(),
        corrections,
        provider: String::new(),
        model: String::new(),
        usage: None,
    }
}

/// The correction as a command: a message into the work in progress, or a new run after its end.
pub(super) fn correction(text: String, phase: TwinPhase, session_id: String) -> Command {
    if phase == TwinPhase::Final {
        return Command::Run(Box::new(RunCommand {
            prompt: text,
            session_id: (!session_id.is_empty()).then_some(session_id),
            actor: Some(Actor::Twin),
            ..RunCommand::default()
        }));
    }
    Command::QueueAdd(Box::new(QueueAdd {
        text,
        mode: Some(QueueItemMode::Steer),
        actor: Some(Actor::Twin),
        ..QueueAdd::default()
    }))
}
