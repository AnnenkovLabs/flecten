//! Runs the calls of an answer and draws the conclusions from their results.

use std::sync::Arc;

use fl_agent_context::{ChatHistory, context_estimate, deliver_tool_media, stamp_batch};
use fl_base::{Result, prompt};
use fl_context::tool_message;
use fl_events::provider::StopReason;
use fl_events::{EventKind, Message, ToolCall, ToolResult};
use fl_ports::{DoneReport, LoopStop};
use fl_prompt::goal::{GoalAction, GoalTurnResult, should_continue};
use fl_tool_exec::{FinishedCall, SpeculativeReadDispatcher, ToolBatch, execute_calls};
use serde_json::json;

use super::pages::blocked_report;
use super::{Engine, Step};
use crate::goal::{done_of, todos_of};
use crate::notices::notify;

/// What the results of a batch changed.
#[derive(Default)]
struct Seen {
    done: Option<DoneReport>,
    has_new_todos: bool,
    has_changed_files: bool,
}

fn failed(error: &str) -> ToolResult {
    ToolResult {
        error: Some(error.to_owned()),
        ..ToolResult::default()
    }
}

/// Answers every call of the newest answer that has no result yet, so that the history stays valid
/// for the provider.
pub(super) fn settle_unfulfilled(
    history: &ChatHistory,
    calls: &[ToolCall],
    results: &[FinishedCall],
) {
    let mut messages = history.edit();
    let is_newest = |message: &&Message| message.as_assistant().is_none();
    let answered: Vec<String> = messages
        .iter()
        .rev()
        .take_while(is_newest)
        .filter_map(|message| message.as_tool().map(|result| result.tool_call_id.clone()))
        .collect();
    for (index, call) in calls.iter().enumerate() {
        if answered.contains(&call.id) {
            continue;
        }
        let interrupted = || ToolResult {
            data: Some(json!({ "errorKind": "aborted", "aborted": true })),
            ..failed("Tool call was interrupted before completion.")
        };
        let result = results.get(index).map(|finished| finished.result.clone());
        let result = result.unwrap_or_else(interrupted);
        messages.push(tool_message(call, &result).into());
    }
}

impl Engine {
    /// Runs the calls. When the output limit cut the answer, its last call is not whole: it gets an
    /// error, and the calls before it run like any others.
    pub(super) async fn run_tools(
        &mut self,
        calls: Vec<ToolCall>,
        is_cut: bool,
        speculative: Option<Arc<SpeculativeReadDispatcher>>,
    ) -> Result<Step> {
        let whole = if is_cut { calls.len() - 1 } else { calls.len() };
        let tools = &self.options.base.tools;
        let can_run = |call: &ToolCall| call.args.is_object() && tools.prepare(call).is_ok();
        if is_cut && !(whole > 0 && calls[..whole].iter().all(can_run)) {
            if let Some(speculative) = speculative {
                speculative.cancel_all();
            }
            return Ok(self.refuse_cut(&calls));
        }
        self.continuations.reset_for_tool_use();
        let mut execution = self.execution.clone();
        execution.speculative = speculative;
        let batch = execute_calls(calls[..whole].to_vec(), execution).await;
        let (seen, results) = self.take_results(&calls, whole, batch).await?;
        self.conclude(&calls, &results, seen).await
    }

    /// Ends the calls of an answer of which nothing can run.
    fn refuse_cut(&mut self, calls: &[ToolCall]) -> Step {
        for call in calls {
            let result = self.cut_result(call);
            self.options
                .history
                .push(tool_message(call, &result).into());
        }
        if self.wants_stop() {
            self.finish_turn("stopped");
            return self.end_with_text(LoopStop::Stopped);
        }
        let limit = self.options.continuations;
        if self.continuations.take_length(StopReason::MaxTokens, limit) {
            self.finish_turn("continue_length");
            return Step::Next;
        }
        self.finish_turn("end");
        self.end_with_text(LoopStop::End)
    }

    fn cut_result(&self, call: &ToolCall) -> ToolResult {
        let result = failed(&prompt!("loop/truncated-call.md", trim));
        self.emit(EventKind::ToolStarted { call: call.clone() });
        self.emit(EventKind::ToolFinished {
            call: call.clone(),
            result: Box::new(result.clone()),
        });
        result
    }

    /// Puts the results into the history with what the guards say about them.
    async fn take_results(
        &mut self,
        calls: &[ToolCall],
        whole: usize,
        batch: ToolBatch,
    ) -> Result<(Seen, Vec<ToolResult>)> {
        let ToolBatch {
            mut results,
            failure,
        } = batch;
        if failure.is_none() && whole < calls.len() {
            results.push(FinishedCall {
                result: self.cut_result(&calls[whole]),
                rejected_input: false,
            });
        }
        let mut seen = Seen::default();
        for (index, (call, finished)) in calls.iter().zip(&results).enumerate() {
            let result = &finished.result;
            let mut observed = if index < whole {
                self.guards.observe(call, result.clone()).await
            } else {
                result.clone()
            };
            if self.options.turn_meter && index + 1 == calls.len() {
                let meter = self.meter();
                observed.notice = Some(match observed.notice {
                    Some(notice) if !notice.is_empty() => format!("{notice}\n{meter}"),
                    _ => meter,
                });
            }
            self.options
                .history
                .push(tool_message(call, &observed).into());
            seen.has_changed_files |= self.verifier.observe(call, result);
            if let Some(todos) = todos_of(result) {
                self.goal.with(|goal| goal.apply_todos(&todos));
                seen.has_new_todos = true;
            }
            // More was to come after a cut answer, so it cannot end the run.
            if whole == calls.len()
                && let Some(done) = done_of(result)
            {
                self.goal.mark_done(&done);
                seen.done = Some(done);
            }
        }
        if let Some(failure) = failure {
            // The calls that ran keep their results.
            settle_unfulfilled(&self.options.history, calls, &results);
            return Err(failure);
        }
        stamp_batch(&self.options.history, &self.options);
        self.recovery
            .observe(&self.options.history.messages(), &results);
        let results = results.into_iter().map(|finished| finished.result);
        Ok((seen, results.collect()))
    }

    async fn conclude(
        &mut self,
        calls: &[ToolCall],
        results: &[ToolResult],
        seen: Seen,
    ) -> Result<Step> {
        if let Some(shadow) = self
            .shadow
            .as_ref()
            .filter(|_| seen.has_changed_files && seen.done.is_none())
        {
            shadow.on_mutation();
        }
        let options = &self.options;
        deliver_tool_media(&options.history, calls, results, options).await;
        // Read now: a compaction replaces the call that blocked the page.
        let blocked = self.pages.as_ref().and_then(|pages| pages.blocked());
        let has_page_ended = self.apply_page_calls(calls, results).await?;
        let mut done = seen.done;
        let has_worked = seen.has_new_todos || results.iter().any(|result| result.ok);
        let can_finish = self.pages.as_ref().is_some_and(|pages| pages.can_finish());
        if can_finish && (has_page_ended || has_worked) {
            let prepared = self.prepared_result();
            done = self.publish(prepared).or(done);
        }
        if self.wants_stop() {
            self.finish_turn("stopped");
            return Ok(self.end_with_text(LoopStop::Stopped));
        }
        let stuck = self
            .guards
            .fatal_stuck()
            .map(|stuck| (stuck.to_owned(), None, "tool_error_loop"));
        let dead_end = stuck.or_else(|| {
            let page = blocked?;
            Some((blocked_report(&page), Some(page.summary), "page_blocked"))
        });
        if let Some((report, reason, name)) = dead_end {
            self.goal.block(reason.as_deref().unwrap_or(&report));
            self.finish_turn(name);
            self.last_text.clone_from(&report);
            return Ok(self.end(LoopStop::End, report));
        }
        if let Some(done) = done {
            return self.finish_done(done).await;
        }
        if seen.has_new_todos
            && let Some(step) = self.follow_checklist()
        {
            return Ok(step);
        }
        self.finish_turn("tool_use");
        if self.is_cancelled() {
            return Ok(self.end_with_text(LoopStop::Stopped));
        }
        Ok(Step::Next)
    }

    /// What a changed checklist means for the goal.
    fn follow_checklist(&mut self) -> Option<Step> {
        let last = GoalTurnResult::default();
        let decision = self.goal.with(|goal| should_continue(goal, Some(&last)))?;
        match decision.action {
            GoalAction::Blocked => {
                self.goal.block(&decision.reason);
                self.finish_turn("goal_blocked");
                Some(self.end_with_text(LoopStop::End))
            }
            GoalAction::Continue => {
                self.continuations.note_goal_continuation();
                notify(&self.options, &self.goal.reminder());
                self.finish_turn("continue_goal");
                Some(Step::Next)
            }
            _ => None,
        }
    }

    /// A line about context, cache, time and step.
    fn meter(&self) -> String {
        let base = &self.options.base;
        let usage = self.progress.usage;
        let used = match self.context_tokens {
            0 => context_estimate(&base.system, &self.options.history.messages(), &*base.tools),
            tokens => tokens,
        };
        let cached = match usage.input {
            0 => 0,
            input => (usage.cached as f64 / input as f64 * 100.0).round() as u64,
        };
        let seconds = self.started.elapsed().as_secs_f64().round().max(1.0) as u64;
        let used = fl_base::json::to_fixed(used as f64 / 1000.0, 1);
        let window = (base.limits.window as f64 / 1000.0).round() as u64;
        let step = self.turns;
        format!("[meter: ctx {used}k/{window}k | cache {cached}% | {seconds}s | step {step}]")
    }
}
