//! Names a chat after its first message and again after its fifth.

use fl_base::{Result, strings, utf16};
use fl_events::event::TitleSource;
use fl_events::storage::SessionListOptions;
use fl_events::{Event, EventKind};

use super::{Limits, SESSION_CACHE_LIMIT, SmallTasks, SmallTasksTarget, clean_small_task_output};
use crate::lru;
use crate::title_context::{build_title_input, collect_title_context};

const AGAIN_AT: usize = 5;

impl SmallTasks {
    pub(super) async fn title(
        &self,
        session_id: String,
        prompt: String,
        target: SmallTasksTarget,
    ) -> Result<()> {
        if self.has_custom_title(&session_id) {
            return Ok(());
        }
        let events = self.0.logs.read(&session_id).await.unwrap_or_default();
        let events: Vec<&Event> = events.iter().map(|timed| &timed.event).collect();
        let context = collect_title_context(&events, &prompt);
        if context.custom_title {
            self.mark_custom_title(&session_id);
            return Ok(());
        }
        let count = {
            let mut state = self.state();
            let before = state.prompt_counts.get(&session_id).copied().unwrap_or(0);
            let count = context.prompts.len().max(before + 1);
            lru::put(
                &mut state.prompt_counts,
                session_id.clone(),
                count,
                SESSION_CACHE_LIMIT,
            );
            count
        };
        if count != 1 && count != AGAIN_AT {
            return Ok(());
        }
        let sessions = self
            .0
            .logs
            .list(SessionListOptions::default())
            .await
            .unwrap_or_default();
        let named = |id: &str| {
            sessions
                .iter()
                .any(|s| s.id == id && s.custom_title == Some(true))
        };
        if named(&session_id) {
            self.mark_custom_title(&session_id);
            return Ok(());
        }
        let input = if count == 1 {
            let first = utf16::head(strings::trim(&prompt), 400).to_owned();
            build_title_input(&[first], &[])
        } else {
            build_title_input(&context.prompts, &context.summaries)
        };
        if input.is_empty() {
            return Ok(());
        }
        let system = fl_base::prompt!("session-title.md").into_owned();
        let raw = self
            .complete(
                Some(session_id.clone()),
                target,
                system,
                input,
                Limits::short(),
            )
            .await?;
        let title = clean_small_task_output(&raw, 72);
        if title.is_empty() || self.has_custom_title(&session_id) {
            return Ok(());
        }
        let renamed = self
            .0
            .logs
            .rename(&session_id, &title, TitleSource::Auto)
            .await?;
        if renamed.custom_title == Some(true) {
            self.mark_custom_title(&session_id);
            return Ok(());
        }
        let kind = EventKind::SessionTitled {
            title: renamed.title,
            source: TitleSource::Auto,
        };
        let event = Event::new(&session_id, kind);
        self.0.logs.persist(event.clone()).await?;
        (self.0.publish)(event);
        Ok(())
    }
}
