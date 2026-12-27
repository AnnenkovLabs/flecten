//! The words of a chat that a record can rest on, and the check of the model's quotes.

use fl_base::hash::sha256_hex;
use fl_base::redact::{Redactor, redact};
use fl_base::{Error, Result};
use fl_events::Message;
use fl_events::memory::{MemoryEvidence, MemoryRole};
use fl_events::memory_command::{EvidenceRole, MemoryCandidate};

/// SHA-256 of a text as hex.
pub fn memory_digest(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

/// Tools whose results are our own bookkeeping or words that a model wrote, so nothing they show was
/// observed. A new tool that returns the text of a model belongs here.
const UNPROVEN: [&str; 10] = [
    "memory",
    "done",
    "context",
    "task",
    "agent_chat",
    "worker",
    "ask_talker",
    "chats",
    "chat_search",
    "review_results",
];

/// The human's own words and the tool results, oldest first.
pub fn memory_sources(messages: &[Message], session_id: &str) -> Vec<MemoryEvidence> {
    let source = |role, quote: &str, reference: String| MemoryEvidence {
        session_id: session_id.to_owned(),
        role,
        quote: quote.to_owned(),
        digest: memory_digest(quote),
        reference,
    };
    let of = |(index, message): (usize, &Message)| match message {
        Message::User(turn) => {
            let words = turn.memory_source.as_deref()?;
            Some(source(MemoryRole::User, words, format!("user:{index}")))
        }
        Message::Tool(result) if !UNPROVEN.contains(&result.name.as_str()) => Some(source(
            MemoryRole::Tool,
            &result.content,
            result.tool_call_id.clone(),
        )),
        _ => None,
    };
    messages.iter().enumerate().filter_map(of).collect()
}

/// `text` without credentials and known secrets.
pub fn safe_memory_text(text: &str, secrets: &[String]) -> String {
    Redactor::new(secrets).text(&redact(text)).into_owned()
}

/// The sources behind a candidate; fails when it may not be saved.
pub fn validate_evidence(
    candidate: &MemoryCandidate,
    sources: &[MemoryEvidence],
    system: &str,
    secrets: &[String],
) -> Result<Vec<MemoryEvidence>> {
    let personal = matches!(candidate.kind.as_str(), "preference" | "lesson");
    if personal
        && !candidate
            .evidence
            .iter()
            .any(|item| item.role == EvidenceRole::User)
    {
        return Err(Error::invalid(
            "Preferences and lessons require an exact user correction or preference.",
        ));
    }
    if system.contains(&candidate.content) {
        return Err(Error::invalid(
            "This evidence is already in project/system instructions. Keep one source of truth.",
        ));
    }
    let written = serde_json::to_string(candidate)?;
    if safe_memory_text(&written, secrets) != written {
        return Err(Error::invalid(
            "Memory contains a credential or secret. Save a non-sensitive lesson instead.",
        ));
    }
    let find = |role: EvidenceRole, quote: &str| {
        let role = match role {
            EvidenceRole::User => MemoryRole::User,
            EvidenceRole::Tool => MemoryRole::Tool,
        };
        let found = sources
            .iter()
            .rfind(|source| source.role == role && source.quote.contains(quote));
        let Some(source) = found else {
            return Err(Error::invalid(
                "Evidence must exactly quote a real source still available in this conversation. Use sources.",
            ));
        };
        Ok(MemoryEvidence {
            quote: quote.to_owned(),
            ..source.clone()
        })
    };
    candidate
        .evidence
        .iter()
        .map(|item| find(item.role, &item.quote))
        .collect()
}
