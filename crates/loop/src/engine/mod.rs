//! The run itself: one turn after another until something ends it.
//!
//! A turn begins with what arrived meanwhile and a compaction if it is due, asks the model, and
//! then either runs the tools it called or looks at the text it ended with.

mod answer;
mod before;
mod pages;
mod text;
mod tools;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use fl_agent_context::{LoopOptions, PageRuntime};
use fl_base::Result;
use fl_events::event::RunRole;
use fl_events::{EventKind, Usage};
use fl_ports::{DoneReport, LoopResult, LoopStop};
use fl_prompt::goal::{GoalStatus, RetryPolicy};
use fl_tool_exec::{RunGuards, ShadowVerifier, ToolExecution};

use crate::continuations::TurnContinuations;
use crate::goal::RunGoal;
use crate::notices::notify;
use crate::parts::{LoopParts, LoopRun};
use crate::recovery::OutputRecovery;
use crate::retry::{Asked, Asking};
use crate::stream::AnswerProgress;
use crate::verify::CompletionVerifier;

/// What follows a turn.
enum Step {
    Next,
    End(Box<LoopResult>),
}

struct Engine {
    /// The words the run began with, for the critic.
    prompt: String,
    options: LoopOptions,
    parts: LoopParts,
    goal: RunGoal,
    retry: Option<Arc<Mutex<RetryPolicy>>>,
    execution: ToolExecution,
    /// Set for a Worker that can divide its work into pages.
    pages: Option<Arc<PageRuntime>>,
    shadow: Option<Arc<ShadowVerifier>>,
    verifier: CompletionVerifier,
    guards: RunGuards,
    recovery: OutputRecovery,
    continuations: TurnContinuations,
    progress: AnswerProgress,
    started: Instant,
    turns: u32,
    /// Size of the last request with its answer, as the provider counted it.
    context_tokens: u64,
    last_text: String,
}

/// Runs the loop with the options as they are.
pub(crate) async fn run_loop(run: LoopRun) -> Result<LoopResult> {
    let mut engine = Engine::new(run);
    engine.open();
    let result = engine.run().await;
    if let Some(shadow) = &engine.shadow {
        shadow.dispose();
    }
    result
}

impl Engine {
    fn new(run: LoopRun) -> Self {
        let LoopRun {
            prompt,
            mut options,
            goal,
            retry,
            parts,
        } = run;
        options.base.tools = options
            .base
            .tools
            .clone()
            .for_session(&options.history.messages());
        let goal = RunGoal(goal);
        let pages = pages_of(&options);
        let mut execution = execution(&options, &parts, &goal);
        if let Some(pages) = &pages {
            execution.context.context_pages = Some(pages.clone());
        }
        let command = options.shadow_check_command.as_ref();
        let shadow = command.map(|command| ShadowVerifier::new(&execution, command));
        execution.shadow_verifier.clone_from(&shadow);
        let guards = RunGuards::new(
            options.base.tool_context.cwd.clone(),
            &*options.base.tools,
            options.guards.step_reflection,
            options.guards.on_stuck.clone(),
            options.base.emit.clone(),
        );
        let resumed = options.resume;
        Self {
            prompt,
            parts,
            goal,
            retry,
            execution,
            pages,
            shadow,
            verifier: CompletionVerifier::default(),
            guards,
            recovery: OutputRecovery::default(),
            continuations: TurnContinuations::default(),
            progress: AnswerProgress {
                usage: resumed.map_or_else(Usage::default, |resumed| resumed.usage),
                ..AnswerProgress::default()
            },
            started: Instant::now(),
            turns: resumed.map_or(0, |resumed| resumed.turns),
            context_tokens: 0,
            last_text: String::new(),
            options,
        }
    }

    async fn run(&mut self) -> Result<LoopResult> {
        while self.has_turns_left() {
            if let Step::End(result) = self.before_turn().await? {
                return Ok(*result);
            }
            self.turns += 1;
            self.emit(EventKind::TurnStarted {
                turn: self.turns.into(),
            });
            let before = self.goal.mark();
            let asking = Asking {
                options: &self.options,
                execution: &self.execution,
                open: &self.parts.model_stream,
                goal: &self.goal,
                policy: self.retry.as_deref(),
                recovery: &mut self.recovery,
                progress: &mut self.progress,
            };
            let step = match asking.answer().await? {
                Asked::Budget(budget) => self.end(LoopStop::Budget, budget),
                Asked::Answer(answer) => self.settle(*answer, before).await?,
            };
            if let Step::End(result) = step {
                return Ok(*result);
            }
        }
        self.goal.with(|goal| {
            if goal.status == GoalStatus::Active && !goal.remaining_criteria().is_empty() {
                goal.mark_blocked(Some("turn limit reached".to_owned()));
            }
        });
        Ok(self.result(LoopStop::MaxTurns, self.last_text.clone(), None))
    }

    fn has_turns_left(&self) -> bool {
        self.options.max_turns == 0 || self.turns < self.options.max_turns
    }

    fn emit(&self, event: EventKind) {
        (self.options.base.emit)(event);
    }

    fn finish_turn(&self, reason: &str) {
        self.emit(EventKind::TurnFinished {
            turn: self.turns.into(),
            reason: reason.to_owned(),
        });
    }

    fn is_cancelled(&self) -> bool {
        self.options.base.signal.is_aborted()
    }

    /// Whether the run was asked to end after the work in progress.
    fn wants_stop(&self) -> bool {
        self.execution
            .stop_signal
            .as_ref()
            .is_some_and(|stop| stop.is_aborted())
    }

    fn result(
        &self,
        stop_reason: LoopStop,
        summary: String,
        done: Option<DoneReport>,
    ) -> LoopResult {
        LoopResult {
            stop_reason,
            summary,
            turns: self.turns,
            usage: self.progress.usage,
            done,
            last_text: self.last_text.clone(),
            messages: self.options.history.messages().to_vec(),
        }
    }

    fn end(&self, stop: LoopStop, summary: String) -> Step {
        Step::End(Box::new(self.result(stop, summary, None)))
    }

    /// Ends with the last text as the summary.
    fn end_with_text(&self, stop: LoopStop) -> Step {
        self.end(stop, self.last_text.clone())
    }

    fn end_done(&self, done: DoneReport) -> Step {
        let summary = done.summary.clone();
        Step::End(Box::new(self.result(LoopStop::Done, summary, Some(done))))
    }

    /// Sends the work back when a check finds something. Whether it did.
    async fn send_back(&mut self) -> bool {
        let checked = self
            .verifier
            .verify(&self.prompt, &self.options, &self.execution);
        let Some(feedback) = checked.await else {
            return false;
        };
        self.goal.reopen();
        notify(&self.options, &feedback);
        self.finish_turn("critic_repair");
        true
    }
}

fn pages_of(options: &LoopOptions) -> Option<Arc<PageRuntime>> {
    let base = &options.base;
    if base.role != Some(RunRole::Worker) || base.tools.get("context").is_none() {
        return None;
    }
    let archive = base
        .page_writer
        .as_ref()
        .and_then(|writer| writer.archive());
    let tools = base.tools.list();
    let read_only = tools.iter().filter(|tool| !tool.spec().mutating);
    let read_only = read_only.map(|tool| tool.spec().name.clone()).collect();
    Some(Arc::new(PageRuntime::new(
        options.history.reader(),
        archive,
        read_only,
    )))
}

fn execution(options: &LoopOptions, parts: &LoopParts, goal: &RunGoal) -> ToolExecution {
    let base = &options.base;
    let goal = goal.clone();
    let mut execution = ToolExecution::new(
        base.tools.clone(),
        base.tool_context.clone(),
        parts.nested.clone(),
        base.emit.clone(),
    );
    execution.stop_signal.clone_from(&base.stop_signal);
    execution.hooks.clone_from(&base.hooks);
    execution.calls.clone_from(&options.calls);
    execution
        .persist_tool_start
        .clone_from(&options.persist_tool_start);
    execution.parallel_tools = options.parallel_tools;
    execution.remaining_criteria = Some(Arc::new(move || goal.remaining()));
    execution.provider = Some(base.provider.clone());
    execution.user_source.clone_from(&options.user_source);
    execution
}
