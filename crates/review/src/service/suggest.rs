//! Scope suggestions: made in the background, one request at a time, kept on disk.

use fl_base::{Abort, Result};
use fl_proto_services::review::{ReviewReply, ReviewSuggestInput};
use fl_proto_services::review_run::{ReviewSuggestStatus, ReviewSuggestions};

use super::ReviewService;
use crate::agents::suggest::run_scope_suggestions;
use crate::runner::lock;

impl ReviewService {
    pub(super) async fn current_suggestions(&self) -> Option<ReviewSuggestions> {
        let read = std::mem::replace(&mut lock(&self.0.state).suggestions_read, true);
        if !read {
            let stored = self.0.storage.suggestions().await;
            let mut state = lock(&self.0.state);
            if state.suggestions.is_none() {
                state.suggestions = stored;
            }
        }
        lock(&self.0.state).suggestions.clone()
    }

    /// Cancels the request for suggestions; the last finished set stays.
    pub async fn unsuggest(&self) -> Result<ReviewReply> {
        {
            let mut state = lock(&self.0.state);
            if let Some(abort) = state.suggesting.take() {
                abort.cancel();
                state.suggestions = None;
                // The stored set is read again.
                state.suggestions_read = false;
            }
        }
        Ok(ReviewReply {
            suggestions: self.current_suggestions().await,
            ..ReviewReply::default()
        })
    }

    /// Starts scope suggestions in the background; the window polls `overview` for them.
    pub async fn suggest(&self, input: ReviewSuggestInput) -> Result<ReviewReply> {
        let previous = self.current_suggestions().await;
        let reply = |suggestions| ReviewReply {
            suggestions,
            ..ReviewReply::default()
        };
        let (abort, kept, running) = {
            let mut state = lock(&self.0.state);
            if state.suggesting.is_some() {
                return Ok(reply(state.suggestions.clone()));
            }
            let abort = Abort::new();
            state.suggesting = Some(abort.clone());
            let kept = previous.unwrap_or(ReviewSuggestions {
                status: ReviewSuggestStatus::Running,
                generated_at: None,
                areas: Vec::new(),
                lenses: Vec::new(),
                sessions: Vec::new(),
                error: None,
            });
            let kept = ReviewSuggestions {
                generated_at: None,
                error: None,
                ..kept
            };
            let running = ReviewSuggestions {
                status: ReviewSuggestStatus::Running,
                ..kept.clone()
            };
            state.suggestions = Some(running.clone());
            (abort, kept, running)
        };
        let service = self.clone();
        let work = async move {
            let inner = &service.0;
            let model = input.model.unwrap_or_else(|| inner.deps.default_model());
            let ran = run_scope_suggestions(
                &inner.deps,
                &inner.reader,
                &model,
                input.language.as_deref(),
                &abort,
            )
            .await;
            let next = ran.unwrap_or_else(|error| {
                let message = fl_base::redact::redact(&error.message);
                ReviewSuggestions {
                    status: ReviewSuggestStatus::Failed,
                    error: Some(fl_base::utf16::head(&message, 400).to_owned()),
                    ..kept
                }
            });
            // Whoever cancels forgets the request.
            if abort.is_aborted() {
                return;
            }
            if next.status == ReviewSuggestStatus::Ready {
                let _ = inner.storage.save_suggestions(&next).await;
            }
            let mut state = lock(&inner.state);
            if !abort.is_aborted() {
                state.suggesting = None;
                state.suggestions = Some(next);
            }
        };
        fl_base::task::spawn("review suggestions", Box::pin(work));
        Ok(reply(Some(running)))
    }
}
