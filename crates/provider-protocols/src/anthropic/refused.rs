//! Thinking that an API refused to take back.
//!
//! Newer Claude models refuse earlier thinking once the system prompt, the tools or a message
//! before it changed. The error has no code of its own, and the documentation says to recognize it
//! by its words:
//! <https://platform.claude.com/docs/en/build-with-claude/preserved-thinking/fix-bound-to-a-different-conversation>

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use fl_base::Error;
use fl_base::hash::sha256;
use fl_provider_wire::{Origin, ProviderError, TransportReason};
use indexmap::IndexSet;
use serde_json::Value;

use crate::fields::{JsonObject, list, text};

const REFUSAL: &str = "The block is bound to a different conversation";
const MAX_REFUSED: usize = 20_000;

/// By hash, the oldest first: refused thinking stays invalid on every later request.
// shortcut: held in memory, so after a restart one refused request finds it again; store it with
// the chat if that extra request matters.
static REFUSED: LazyLock<Mutex<IndexSet<[u8; 32]>>> = LazyLock::new(Mutex::default);

fn refused() -> MutexGuard<'static, IndexSet<[u8; 32]>> {
    REFUSED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The part of a block that proves where its thinking came from.
fn hash_of(block: &Value) -> Option<[u8; 32]> {
    let block = block.as_object()?;
    let proof = match text(block, "type")? {
        "thinking" => text(block, "signature")?,
        "redacted_thinking" => text(block, "data")?,
        _ => return None,
    };
    Some(sha256(proof.as_bytes()))
}

pub(super) fn is_refused(block: &Value) -> bool {
    let refused = refused();
    !refused.is_empty() && hash_of(block).is_some_and(|hash| refused.contains(&hash))
}

/// Whether an API refused the thinking in a request.
pub(super) fn is_refusal(error: &Error) -> bool {
    ProviderError::of(error).is_some_and(|detail| {
        detail.origin == Origin::Transport(TransportReason::Http)
            && detail.status == Some(400)
            && detail.body.contains(REFUSAL)
    })
}

/// Notes the thinking of a refused request. True when the same request without it can work.
pub(super) fn refuse_thinking(body: &JsonObject) -> bool {
    let blocks = list(body, "messages")
        .into_iter()
        .flatten()
        .filter_map(|message| list(message.as_object()?, "content"))
        .flatten();
    let mut refused = refused();
    let mut is_new = false;
    for hash in blocks.filter_map(hash_of) {
        is_new |= refused.insert(hash);
    }
    let excess = refused.len().saturating_sub(MAX_REFUSED);
    refused.drain(..excess);
    is_new
}
