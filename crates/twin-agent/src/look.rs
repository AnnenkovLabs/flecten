//! One look at a chat: the question to its agent, and the answer as a decision.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::strings::trim;
use fl_base::{Abort, Error, Result, codes};
use fl_events::command::{RunCommand, StopMode};
use fl_events::{Command, EventKind, RunStopReason};
use fl_ports::EventListener;
use fl_proto_services::twin::TwinDecision;
use serde_json::Value;

use crate::agents::{Agent, lock};
use crate::answer::twin_answer;
use crate::target::TwinTarget;
use crate::usage::Spending;
use crate::workspace::TwinWorkspace;

/// How long one look may take. The watched agent never waits for it.
const LOOK_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// One question about a chat.
pub(crate) struct Look {
    pub chat: String,
    pub target: TwinTarget,
    pub workspace: TwinWorkspace,
    pub message: String,
    pub signal: Abort,
}

/// What the events of a session told during one look.
#[derive(Default)]
struct Heard {
    spending: Spending,
    text: String,
}

fn listener(heard: Arc<Mutex<Heard>>, target: TwinTarget) -> EventListener {
    Arc::new(move |event| match &event.kind {
        EventKind::Usage {
            usage,
            provider,
            model,
            ..
        } => {
            let spending = &mut lock(&heard).spending;
            spending.charge(&target, provider.as_deref(), model.as_deref(), usage);
        }
        EventKind::UsageUnavailable { .. } => lock(&heard).spending.unreported(),
        EventKind::MessageFinished(message) if !trim(&message.text).is_empty() => {
            lock(&heard).text = message.text.clone();
        }
        _ => {}
    })
}

/// Runs one message to its end and gives the last text.
async fn run(
    agent: &Agent,
    prompt: String,
    heard: &Mutex<Heard>,
    deadline: &Abort,
) -> Result<String> {
    deadline.check()?;
    lock(heard).text.clear();
    let mut run = agent.handle.send(Command::Run(Box::new(RunCommand {
        prompt,
        // A run without a name would start another conversation.
        session_id: Some(agent.session_id.clone()),
        ..RunCommand::default()
    })));
    let reply = tokio::select! {
        biased;
        reply = &mut run => reply,
        _ = deadline.cancelled() => {
            let stop = Command::Stop { mode: Some(StopMode::Force), worker_only: false };
            let _ = agent.handle.send(stop).await;
            run.await
        }
    };
    deadline.check()?;
    let result = reply?.into_run();
    let result = result.ok_or_else(|| Error::internal("The look of Twin did not run."))?;
    if !matches!(result.stop_reason, RunStopReason::End | RunStopReason::Done) {
        let message = match result.summary.as_str() {
            "" => format!("Twin stopped early: {}", result.stop_reason.as_str()),
            summary => summary.to_owned(),
        };
        return Err(Error::new(codes::PROVIDER_FAILED, message));
    }
    let text = std::mem::take(&mut lock(heard).text);
    Ok(match text.is_empty() {
        true => result.summary,
        false => text,
    })
}

impl Look {
    /// Asks the agent and reads its decision. An error has a `TwinFailure` with what it cost.
    pub async fn ask(&self, agent: &Agent) -> Result<TwinDecision> {
        let heard = Arc::<Mutex<Heard>>::default();
        let _events = agent
            .handle
            .subscribe(listener(heard.clone(), self.target.clone()));
        let decision = self.decide(agent, &heard).await;
        decision.map_err(|error| {
            let usage = lock(&heard).spending.view();
            self.target.failure(error, usage, false)
        })
    }

    async fn decide(&self, agent: &Agent, heard: &Mutex<Heard>) -> Result<TwinDecision> {
        let deadline = self.signal.with_timeout(LOOK_TIMEOUT);
        let answer = run(agent, self.message.clone(), heard, &deadline).await?;
        if let Ok(decision) = self.read(&answer, heard) {
            return Ok(decision);
        }
        let repair = fl_base::prompt!("twin-repair.md", trim).into();
        let answer = run(agent, repair, heard, &deadline).await?;
        self.read(&answer, heard)
    }

    fn read(&self, answer: &str, heard: &Mutex<Heard>) -> Result<TwinDecision> {
        let Value::Object(mut fields) = twin_answer(answer)? else {
            return Err(Error::invalid("Twin did not return a JSON object."));
        };
        let usage = serde_json::to_value(lock(heard).spending.view())?;
        let model = &self.target.model;
        fields.insert("usage".to_owned(), usage);
        fields.insert("provider".to_owned(), model.provider_id.clone().into());
        fields.insert("model".to_owned(), model.model.clone().into());
        Ok(TwinDecision::parse(Value::Object(fields))?)
    }
}
