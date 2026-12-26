//! The definitions a model request carries. They are never added to the transcript or memory.

use std::sync::Arc;

use fl_base::markdown::markdown_data;
use fl_base::redact::Redactor;
use fl_base::{BoxFuture, Error, Result};
use fl_events::Message;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, ToolSafety};
use fl_ports::{DictionaryPort, ExecutionBoundary, MemoryAccess, SessionOptions};
use fl_proto::Validate;
use fl_proto::dictionary::DictionaryRecord;

use super::matcher::effective_entries;
use super::{DictionaryMatch, match_dictionary, render_dictionary_match};
use crate::tokenizer::estimate_messages;
use crate::types::PROFILE_4;

const MAX_ENTRIES: usize = 5_500;
const MAX_DELIVERY_TOKENS: u64 = 1_200;

/// The dictionary of one session.
pub struct DictionaryRuntime {
    port: Arc<dyn DictionaryPort>,
    secrets: Vec<String>,
    /// Ids and aliases delivered before, oldest first; a term stays defined for the session.
    active: Vec<(String, String)>,
    prompt: String,
}

fn parse(entries: Vec<DictionaryRecord>) -> Result<Vec<DictionaryRecord>> {
    if entries.len() > MAX_ENTRIES {
        return Err(Error::invalid(format!(
            "The dictionary holds more than {MAX_ENTRIES} entries"
        )));
    }
    entries
        .into_iter()
        .map(|mut entry| {
            if entry.source.is_none() {
                return Err(Error::invalid(format!("{}: source is required", entry.id)));
            }
            entry
                .validate("")
                .map_err(|issue| Error::invalid(issue.to_string()))?;
            Ok(entry)
        })
        .collect()
}

impl DictionaryRuntime {
    pub fn new(port: Arc<dyn DictionaryPort>, prompt: &str, secrets: Vec<String>) -> Self {
        Self {
            port,
            secrets,
            active: Vec::new(),
            prompt: prompt.to_owned(),
        }
    }

    /// Takes the newest words of the human.
    pub fn observe(&mut self, prompt: &str) {
        prompt.clone_into(&mut self.prompt);
    }

    fn matches(&mut self, entries: &[DictionaryRecord]) -> Vec<DictionaryMatch> {
        let current = match_dictionary(&self.prompt, entries);
        let effective = effective_entries(entries);
        let mut matches = Vec::new();
        for (id, alias) in &self.active {
            if let Some(entry) = effective.iter().find(|entry| entry.id == *id) {
                let latest = current.iter().find(|found| found.entry.id == *id);
                matches.push(DictionaryMatch {
                    entry: (*entry).clone(),
                    matched_alias: latest.map_or(alias, |found| &found.matched_alias).clone(),
                });
            }
        }
        for found in current {
            if !self.active.iter().any(|(id, _)| *id == found.entry.id) {
                matches.push(found);
            }
        }
        self.active = matches
            .iter()
            .map(|found| (found.entry.id.clone(), found.matched_alias.clone()))
            .collect();
        matches
    }

    fn bounded(&self, body: &str, budget: u64) -> Option<Message> {
        let instructions = fl_base::prompt!("dictionary.md", trim);
        let content = format!("{instructions}\n\n{body}");
        let content = Redactor::new(&self.secrets).text(&content).into_owned();
        let message = Message::user(content);
        let tokens = estimate_messages(std::slice::from_ref(&message), PROFILE_4).tokens;
        (tokens <= budget.min(MAX_DELIVERY_TOKENS)).then_some(message)
    }

    /// The message with the definitions of this request, within `budget_tokens`.
    pub fn delivery(&mut self, budget_tokens: u64) -> BoxFuture<'_, Option<Message>> {
        Box::pin(async move {
            if budget_tokens == 0 {
                return None;
            }
            let entries = match self.port.list().await.and_then(parse) {
                Ok(entries) => entries,
                Err(error) => {
                    let body = markdown_data(
                        "Dictionary status",
                        &[("Status", Some("unavailable".to_owned()))],
                        &error.message,
                    );
                    return self.bounded(&body, budget_tokens);
                }
            };
            let mut blocks: Vec<String> = Vec::new();
            for mut found in self.matches(&entries) {
                let redactor = Redactor::new(&self.secrets);
                found.entry.definition = redactor.text(&found.entry.definition).into_owned();
                let block = render_dictionary_match(&found, &|candidate| {
                    let mut all = blocks.join("\n\n");
                    if !all.is_empty() {
                        all.push_str("\n\n");
                    }
                    all.push_str(candidate);
                    self.bounded(&all, budget_tokens).is_some()
                });
                blocks.extend(block);
            }
            if blocks.is_empty() {
                return None;
            }
            self.bounded(&blocks.join("\n\n"), budget_tokens)
        })
    }
}

/// Whether the memory file of the project may be used in the background. It never asks the user.
pub fn memory_allowed<'a>(
    options: &'a SessionOptions,
    session_id: &'a str,
    access: MemoryAccess,
) -> BoxFuture<'a, bool> {
    Box::pin(async move {
        if let Some(permissions) = &options.permissions {
            let action = match access {
                MemoryAccess::Read => PermissionAction::Read,
                MemoryAccess::Write => PermissionAction::Write,
            };
            let mut request =
                PermissionRequest::new(action, "memory", &options.cwd.to_string_lossy());
            let path = options.cwd.join(".flecten").join("memory.json");
            request.path = Some(path.to_string_lossy().into_owned());
            request.safety = Some(ToolSafety::Bounded);
            request.session_id = Some(session_id.to_owned());
            let policy = permissions.check(&request).policy;
            if !matches!(policy, PermissionPolicy::Auto | PermissionPolicy::Allow) {
                return false;
            }
        }
        let boundary: ExecutionBoundary = match &options.security {
            Some(current) => current(),
            None => options.boundary.clone(),
        };
        match boundary.sandbox {
            Some(sandbox) => sandbox.check_memory(access).await.allowed,
            None => true,
        }
    })
}

/// A dictionary that reads only while the session may read memory.
struct Guarded {
    port: Arc<dyn DictionaryPort>,
    options: SessionOptions,
    session_id: String,
}

impl DictionaryPort for Guarded {
    fn list(&self) -> BoxFuture<'_, Result<Vec<DictionaryRecord>>> {
        Box::pin(async move {
            if !memory_allowed(&self.options, &self.session_id, MemoryAccess::Read).await {
                return Ok(Vec::new());
            }
            self.port.list().await
        })
    }
}

/// The dictionary of a session, when its options have one.
pub fn session_dictionary(
    options: &SessionOptions,
    prompt: &str,
    session_id: &str,
) -> Option<DictionaryRuntime> {
    let port = options.dictionary.clone()?;
    let secrets = options
        .secrets
        .as_ref()
        .map_or_else(Vec::new, |read| read());
    let guarded = Guarded {
        port,
        options: options.clone(),
        session_id: session_id.to_owned(),
    };
    Some(DictionaryRuntime::new(Arc::new(guarded), prompt, secrets))
}
