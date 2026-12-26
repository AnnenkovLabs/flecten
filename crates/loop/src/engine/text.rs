//! An answer that ends without a call: is the work done, or does the run go on?

use fl_base::{Result, prompt};
use fl_events::event::RunRole;
use fl_events::provider::StopReason;
use fl_ports::{DoneReport, LoopStop, ResponseFormat};
use fl_prompt::goal::{GoalAction, GoalEvidence, GoalTurnResult, should_continue};

use super::answer::{FinalText, is_visible};
use super::{Engine, Step};
use crate::goal::GoalMark;
use crate::notices::notify;
use crate::steering::close_mailbox;

impl Engine {
    fn go_on(&self, notice: &str, reason: &str) -> Step {
        notify(&self.options, notice);
        self.finish_turn(reason);
        Step::Next
    }

    /// Ends the run or tells the model why it goes on.
    pub(super) async fn settle_text(
        &mut self,
        answer: FinalText,
        before: Option<GoalMark>,
    ) -> Result<Step> {
        let is_empty = !is_visible(&answer.text);
        if !is_empty {
            self.last_text = answer.text;
        }
        if let Some(issue) = answer.issue {
            let is_worker = self.options.base.role == Some(RunRole::Worker);
            if is_worker && self.continuations.take_page_incomplete() {
                return Ok(self.go_on(&issue, "completion_deferred"));
            }
            self.finish_turn("completion_deferred");
            return Ok(self.end(LoopStop::End, String::new()));
        }
        if self.wants_stop() {
            self.finish_turn("stopped");
            return Ok(self.end_with_text(LoopStop::Stopped));
        }
        let limit = self.options.continuations;
        if self.continuations.take_length(answer.stop, limit) {
            let notice = prompt!("loop/continue-length.md", trim);
            return Ok(self.go_on(&notice, "continue_length"));
        }
        let is_cut = answer.stop == StopReason::MaxTokens;
        if !is_cut && is_empty && self.continuations.take_empty(limit) {
            // An empty claim does not count: the model is asked for an answer.
            self.goal.reopen();
            let notice = prompt!("loop/continue-empty.md", trim);
            return Ok(self.go_on(&notice, "continue_empty"));
        }
        if self.pages.as_ref().is_some_and(|pages| !pages.can_finish()) {
            if !self.continuations.take_page_incomplete() {
                self.finish_turn("end");
                return Ok(self.end_with_text(LoopStop::End));
            }
            let notice = prompt!("loop/continue-page.md", trim);
            return Ok(self.go_on(&notice, "page_incomplete"));
        }
        if let Some(done) = answer.done {
            return self.finish_done(done).await;
        }
        if let Some(step) = self.follow_goal(before).await? {
            return Ok(step);
        }
        let is_free_form = matches!(
            self.options.response_format,
            Some(ResponseFormat::Structured | ResponseFormat::Conversation | ResponseFormat::Plain)
        );
        if !is_free_form && self.continuations.take_protocol() {
            let notice = prompt!("loop/continue-protocol.md", trim);
            return Ok(self.go_on(&notice, "continue_protocol"));
        }
        if self.has_turns_left() && self.take_messages().await? {
            self.finish_turn("steer");
            return Ok(Step::Next);
        }
        if self.send_back().await {
            return Ok(Step::Next);
        }
        if !self.is_sealed().await? {
            return Ok(Step::Next);
        }
        self.finish_turn(self.continuations.end_reason());
        Ok(self.end_with_text(LoopStop::End))
    }

    /// Ends the run, unless the work does not pass its check.
    pub(super) async fn finish_done(&mut self, done: DoneReport) -> Result<Step> {
        if self.send_back().await || !self.is_sealed().await? {
            return Ok(Step::Next);
        }
        self.finish_turn("done");
        Ok(self.end_done(done))
    }

    /// Closes the mailbox of a subagent, as the last thing before its report: it takes no message
    /// afterwards. One that came during the last answer gets a turn first.
    async fn is_sealed(&self) -> Result<bool> {
        if close_mailbox(&self.options).await? || !self.has_turns_left() {
            return Ok(true);
        }
        self.goal.reopen();
        self.finish_turn("steer");
        Ok(false)
    }

    /// Goes on with a goal that is not reached, and ends with one that is or cannot be.
    async fn follow_goal(&mut self, before: Option<GoalMark>) -> Result<Option<Step>> {
        let last = GoalTurnResult::default();
        let decision = self.goal.with(|goal| should_continue(goal, Some(&last)));
        let (Some(before), Some(decision)) = (before, decision) else {
            return Ok(None);
        };
        Ok(match decision.action {
            GoalAction::Continue => {
                if self
                    .continuations
                    .is_goal_stuck(self.goal.has_progressed(&before))
                {
                    self.goal
                        .block("goal made no progress across repeated turns");
                    self.finish_turn("goal_no_progress");
                    return Ok(Some(self.end_with_text(LoopStop::End)));
                }
                Some(self.go_on(&self.goal.reminder(), "continue_goal"))
            }
            GoalAction::Blocked => {
                self.goal.block(&decision.reason);
                self.finish_turn("goal_blocked");
                Some(self.end_with_text(LoopStop::End))
            }
            GoalAction::Finish => {
                let met = self.goal.with(|goal| {
                    let all = GoalEvidence::from("all acceptance criteria have evidence");
                    goal.has_criteria().then(|| {
                        let _ = goal.mark_met(Some(all));
                        goal.evidence.clone()
                    })
                });
                let Some(evidence) = met.flatten() else {
                    return Ok(None);
                };
                if !self.is_sealed().await? {
                    return Ok(Some(Step::Next));
                }
                self.finish_turn("goal_met");
                Some(self.end_done(DoneReport {
                    summary: self.last_text.clone(),
                    evidence,
                }))
            }
            GoalAction::Ask => None,
        })
    }
}
