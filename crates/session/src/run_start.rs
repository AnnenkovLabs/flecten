//! From a request for a run to its first event.

use std::sync::{Arc, Mutex};

use fl_agent_context::{ChatHistory, PacedClock};
use fl_base::hash::new_id;
use fl_base::strings::trim;
use fl_base::task::detached;
use fl_base::time::now_ms;
use fl_base::{Abort, Error, Result};
use fl_events::event::SessionStarted;
use fl_events::message_time::{MessageTime, TimeOptions, message_time};
use fl_events::{Event, EventKind, RunResult, SentEffort};
use fl_ports::{OnDrop, Pace, RunBudget, RunClock, SessionOptions};
use fl_prompt::goal::{GoalInit, GoalState};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::session_state::SessionPhase;

use crate::active_run::{ActiveRun, budget_abort};
use crate::budget::SessionBudget;
use crate::extras::RunExtras;
use crate::permission_intent::RunAuthority;
use crate::run::{end_broken, run_to_end};
use crate::run_input::{PreparedInput, prepare_session_input};
use crate::runtime::Runtime;

/// What a run is asked to do.
pub(crate) struct RunRequest {
    pub prompt: String,
    /// Instead of the level of the options.
    pub reasoning: Option<ReasoningEffort>,
    pub session_id: Option<String>,
    pub attachments: Vec<String>,
    pub extras: RunExtras,
}

/// Told when a run is over, or why it did not start.
pub(crate) type RunReply = Box<dyn FnOnce(&Arc<Runtime>, Result<RunResult>) + Send>;

/// A run that was let in: nobody else can start one.
struct Admitted {
    options: Arc<SessionOptions>,
    authority: RunAuthority,
    controller: Abort,
}

/// Everything one run works with.
pub(crate) struct Run {
    pub request: RunRequest,
    pub options: Arc<SessionOptions>,
    pub authority: RunAuthority,
    pub prepared: PreparedInput,
    pub history: ChatHistory,
    pub goal: Arc<Mutex<GoalState>>,
    pub clock: Arc<dyn RunClock>,
    pub time: MessageTime,
    pub active: Arc<ActiveRun>,
    /// Ends the run when its time is up.
    pub armed: OnDrop,
}

impl Run {
    pub fn reasoning(&self) -> Option<ReasoningEffort> {
        self.request.reasoning.or(self.options.reasoning)
    }

    /// A click in a generated summary is only answered, without tools, hooks and modules.
    pub fn is_summary_wake(&self) -> bool {
        self.request.extras.summary_wake
    }
}

/// Starts a run in the background. Only a step of the session's task may call this.
pub(crate) fn start_run(runtime: &Arc<Runtime>, request: RunRequest, reply: RunReply) {
    let admitted = match admit(runtime, &request) {
        Ok(admitted) => admitted,
        Err(error) => return reply(runtime, Err(error)),
    };
    let running = runtime.clone();
    let task = fl_base::task::spawn(
        "run",
        Box::pin(async move {
            let whole = whole_run(running.clone(), request, admitted);
            let ended = detached("run", Box::pin(async { Ok(whole.await) })).await;
            running.post(move |runtime| {
                let result = ended.unwrap_or_else(|error| end_broken(runtime, error));
                reply(runtime, result);
            });
        }),
    );
    runtime.state().run_task = Some(task);
}

async fn whole_run(
    runtime: Arc<Runtime>,
    request: RunRequest,
    admitted: Admitted,
) -> Result<RunResult> {
    match prepare(&runtime, request, admitted).await {
        Ok(run) => run_to_end(&runtime, run).await,
        Err(error) => {
            runtime.post(give_up);
            Err(error)
        }
    }
}

fn admit(runtime: &Arc<Runtime>, request: &RunRequest) -> Result<Admitted> {
    let taken = {
        let state = runtime.state();
        state.active.is_some() || state.starting
    };
    if taken {
        return Err(Error::invalid("a run is already active"));
    }
    if trim(&request.prompt).is_empty() {
        return Err(Error::invalid("prompt is required"));
    }
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if request
        .session_id
        .as_deref()
        .is_some_and(|id| !id.chars().all(word))
    {
        return Err(Error::invalid("sessionId is invalid"));
    }
    let options = runtime.options();
    let authority = runtime
        .intent
        .for_run(&options, &request.prompt, &request.extras);
    let controller = Abort::new();
    {
        let mut state = runtime.state();
        state.preparing = Some(controller.clone());
        state.starting = true;
    }
    runtime.publisher.enter(SessionPhase::Running);
    Ok(Admitted {
        options,
        authority,
        controller,
    })
}

/// The run failed before it began.
pub(crate) fn give_up(runtime: &Arc<Runtime>) {
    let deferred = {
        let mut state = runtime.state();
        state.starting = false;
        state.preparing = None;
        std::mem::take(&mut state.deferred)
    };
    runtime.apply(deferred);
    runtime.publisher.enter(SessionPhase::Failed);
    runtime.publish();
}

async fn prepare(runtime: &Arc<Runtime>, request: RunRequest, admitted: Admitted) -> Result<Run> {
    let Admitted {
        options,
        authority,
        controller,
    } = admitted;
    if request.extras.queue_id.is_some() {
        runtime.flush().await?;
    }
    runtime.compaction.settled().await;
    let (session_id, history) = enter_session(runtime, request.session_id.as_deref()).await?;
    let prepared = prepare_session_input(
        &request.prompt,
        &session_id,
        &history.messages(),
        request.attachments.clone(),
        &request.extras,
        &options,
        &runtime.connectors,
    )
    .await?;
    let goal = Arc::new(Mutex::new(GoalState::new(GoalInit {
        budget: options.goal.unwrap_or_default(),
        ..GoalInit::new(session_id.as_str(), prepared.expanded.as_str())
    })?));
    let assigned = options.clock.as_ref().and_then(|clock| clock());
    let limits = match &assigned {
        Some(clock) => clock.limits(options.budgets),
        None => options.budgets,
    };
    let clock = assigned
        .unwrap_or_else(|| Arc::new(PacedClock::new(Pace::default(), limits.max_wall_clock_ms)));
    let time = TimeOptions {
        written_at: request.extras.written_at,
        voice_share: request.extras.voice_share,
        surface: request.extras.surface,
        limit: clock.brief(),
    };
    let budget = SessionBudget::new(limits, options.price.clone(), options.task_budget.clone());
    let active = Arc::new(ActiveRun::new(
        &session_id,
        request.extras.summary_wake,
        controller.clone(),
        budget,
    ));
    let armed = active
        .budget
        .arm(Box::new(move || controller.abort(budget_abort())));
    let run = Run {
        time: message_time(&history.messages(), now_ms(), &time),
        request,
        options,
        authority,
        prepared,
        history,
        goal: goal.clone(),
        clock,
        active: active.clone(),
        armed,
    };
    let started = Event::new(
        &session_id,
        EventKind::SessionStarted(Box::new(started(&run))),
    );
    let begin = runtime.step(move |runtime| {
        {
            let mut state = runtime.state();
            state.starting = false;
            state.preparing = None;
            state.active = Some(active);
            state.goal = Some(goal);
        }
        runtime.deliver(started);
    });
    begin.await?;
    Ok(run)
}

/// Picks the session of the run and its conversation: the one asked for, the one the handle was
/// made for, or a new one.
async fn enter_session(
    runtime: &Arc<Runtime>,
    requested: Option<&str>,
) -> Result<(String, ChatHistory)> {
    let selected = {
        let state = runtime.state();
        let own = state
            .session_id
            .clone()
            .filter(|_| state.history_of.is_none());
        requested.map(str::to_owned).or(own)
    };
    if let Some(session_id) = selected {
        let history = runtime.adopt_history(&session_id).await?;
        runtime.state().session_id = Some(session_id.clone());
        return Ok((session_id, history));
    }
    let session_id = new_id("s");
    let mut state = runtime.state();
    state.history = ChatHistory::default();
    state.history_of = Some(session_id.clone());
    state.session_id = Some(session_id.clone());
    Ok((session_id, state.history.clone()))
}

fn started(run: &Run) -> SessionStarted {
    let (options, extras, prepared) = (&run.options, &run.request.extras, &run.prepared);
    let reasoning = run.reasoning();
    let yes = |set: bool| set.then_some(true);
    SessionStarted {
        provider: options.provider_id.clone(),
        model: options.model.clone(),
        role: options.role,
        prompt: run.request.prompt.clone(),
        input: (prepared.input != run.request.prompt).then(|| prepared.input.clone()),
        time: Some(run.time.clone()),
        attachments: (!prepared.attached.media.is_empty()).then(|| prepared.attached.media.clone()),
        attachment_snapshot: Some(prepared.attached.snapshot.clone()),
        contexts: (!extras.contexts.is_empty()).then(|| extras.contexts.clone()),
        reasoning,
        effort: Some(SentEffort::from(reasoning)),
        voice_share: extras.voice_share,
        surface: extras.surface,
        difficulty: prepared.difficulty,
        variant: options.variant.clone(),
        system: options
            .prompt_stamp
            .as_deref()
            .filter(|_| options.language.is_none())
            .map(|stamp| Box::new(stamp.clone())),
        queue_id: extras.queue_id.clone(),
        resumed: yes(extras.resumed),
        continuation: yes(extras.continuation),
        internal: yes(extras.internal),
        actor: extras.actor,
        orchestrator: extras.orchestrator.clone(),
        started_by: extras.started_by.clone(),
        budget: run
            .active
            .budget
            .has_limits()
            .then(|| run.active.budget.view()),
        ..SessionStarted::default()
    }
}
