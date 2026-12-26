//! A few words about what a shell command does.

use fl_base::{Result, utf16};
use fl_events::EventKind;

use super::{Limits, SmallTasks, SmallTasksTarget, clean_small_task_output};
use crate::command_events::{ShellCommand, Wrapping};
use crate::lru;

const CACHE_LIMIT: usize = 256;

impl SmallTasks {
    pub(super) async fn explain(
        &self,
        session_id: String,
        command: ShellCommand,
        wrapping: Wrapping,
        target: SmallTasksTarget,
    ) -> Result<()> {
        let hint = self
            .state()
            .latest_prompt
            .get(&session_id)
            .cloned()
            .unwrap_or_default();
        let key = [
            target.provider.clone(),
            target.model.clone(),
            utf16::head(&hint, 60).to_owned(),
            command.command.clone(),
        ];
        let known = self.state().explanations.get(&key).cloned();
        let explanation = match known {
            Some(explanation) => explanation,
            None => {
                let shell = format!("Shell command:\n{}", utf16::head(&command.command, 1000));
                let content = if hint.is_empty() {
                    shell
                } else {
                    format!("User request context: {hint}\n\n{shell}")
                };
                let system = fl_base::prompt!("command-explanation.md").into_owned();
                let raw = self
                    .complete(
                        Some(session_id.clone()),
                        target,
                        system,
                        content,
                        Limits::short(),
                    )
                    .await?;
                let explanation = clean_small_task_output(&raw, 80);
                if explanation.is_empty() {
                    return Ok(());
                }
                lru::put(
                    &mut self.state().explanations,
                    key,
                    explanation.clone(),
                    CACHE_LIMIT,
                );
                explanation
            }
        };
        let kind = EventKind::ToolExplained {
            call_id: command.call_id,
            explanation,
        };
        let event = wrapping.wrap(&session_id, kind);
        self.0.logs.persist(event.clone()).await?;
        (self.0.publish)(event);
        Ok(())
    }
}
