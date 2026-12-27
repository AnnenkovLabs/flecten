//! What happens before the model is asked.

use fl_base::Result;
use fl_events::message::WorkingLanguage;
use fl_events::{Message, SentEffort, UserMessage};
use fl_ports::LoopStop;
use fl_prompt::goal::GoalStatus;

use super::{Engine, Step};
use crate::notices::{deliver_modules, deliver_news, notify};
use crate::retry::compact;
use crate::steering::take_steering;

impl Engine {
    /// Adds the prompt. Another pass goes on with the history as it is: the prompt is in it.
    pub(super) fn open(&self) {
        if self.options.resume.is_some() {
            return;
        }
        self.options.history.push(self.first_message());
        // A notice, so that a reopened chat has it too.
        if let Some(text) = self
            .options
            .preflight_text
            .as_ref()
            .filter(|text| !text.is_empty())
        {
            notify(&self.options, text);
        }
    }

    fn first_message(&self) -> Message {
        let options = &self.options;
        let language = options.base.language.as_ref();
        UserMessage {
            content: self.prompt.clone(),
            synthetic: options.synthetic_prompt,
            sent_at: options.sent_at,
            difficulty: options.difficulty,
            effort: Some(SentEffort::from(options.base.reasoning)),
            memory_source: options.user_source.clone(),
            working_language: language.map(|_| WorkingLanguage::English),
            source_language: language.map(|language| language.language()),
            recordings: options.recordings.clone(),
            images: Some(options.attachments.clone()).filter(|images| !images.is_empty()),
            ..UserMessage::default()
        }
        .into()
    }

    /// Takes messages, passes on news and makes room. Ends the run when it may not go on.
    pub(super) async fn before_turn(&mut self) -> Result<Step> {
        if self.is_cancelled() || self.wants_stop() {
            return Ok(self.end_with_text(LoopStop::Stopped));
        }
        if let Some(budget) = self.exhausted() {
            return Ok(self.end(LoopStop::Budget, budget));
        }
        let is_goal_over = self.goal.with(|goal| {
            if goal.status != GoalStatus::Active {
                return false;
            }
            let is_over = goal.is_budget_exhausted();
            if is_over {
                goal.mark_blocked(Some("goal budget is exhausted".to_owned()));
            } else {
                goal.start();
            }
            is_over
        });
        if is_goal_over == Some(true) {
            return Ok(self.end_with_text(LoopStop::End));
        }
        self.take_messages().await?;
        // Before the compaction, so that a large skill counts toward the context it will occupy.
        deliver_news(&self.options, self.turns == 0).await?;
        let prepared = self.prepared_result();
        if self.checkpoint_page().await? {
            if let Some(done) = self.publish(prepared) {
                return Ok(self.end_done(done));
            }
        } else {
            compact(&self.options, None).await?;
        }
        deliver_modules(&self.options).await?;
        if self.wants_stop() {
            return Ok(self.end_with_text(LoopStop::Stopped));
        }
        Ok(match self.exhausted() {
            Some(budget) => self.end(LoopStop::Budget, budget),
            None => Step::Next,
        })
    }

    /// Adds messages that arrived to the history. Whether there were any.
    pub(super) async fn take_messages(&mut self) -> Result<bool> {
        let has_any = take_steering(&mut self.options).await?;
        self.execution
            .user_source
            .clone_from(&self.options.user_source);
        Ok(has_any)
    }

    fn exhausted(&self) -> Option<String> {
        self.options.budget_exhausted.as_ref()?()
    }
}
