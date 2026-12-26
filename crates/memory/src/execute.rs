//! The operations of the `memory` tool and the candidates of `done`.

use fl_base::markdown::markdown_data;
use fl_base::{Error, Result, utf16};
use fl_events::ToolResult;
use fl_events::memory::{MemoryEvidence, MemoryReconciliation, MemoryRecord, MemoryWrite};
use fl_events::memory_command::{MemoryCandidate, MemoryCommand, MemoryLevel, MemoryReference};
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::catalog::{catalog_reference, memory_topics, record_topics, topic_line};
use crate::checkpoint::parse_candidates;
use crate::read::read_memories;
use crate::render::{memory_active, memory_body, memory_index};
use crate::runtime::MemoryRuntime;
use crate::sources::{memory_sources, safe_memory_text, validate_evidence};

const PAGE_SIZE: usize = 12;
const SOURCE_QUOTE_UNITS: usize = 2400;

fn failed(error: Error) -> ToolResult {
    ToolResult {
        ok: false,
        error: Some(error.message),
        ..ToolResult::default()
    }
}

fn reference(record: &MemoryRecord, level: MemoryLevel) -> MemoryReference {
    MemoryReference {
        id: record.id.clone(),
        revision: record.revision,
        level,
    }
}

fn answer(output: String, references: Option<Vec<MemoryReference>>) -> ToolResult {
    let mut result = ToolResult::ok(output);
    result.data = references.map(|references| json!({ "memoryReferences": references }));
    result
}

fn forgot(record: &MemoryRecord) -> String {
    format!(
        "Forgot memory {}, revision {}. Earlier text is no longer valid.",
        record.id, record.revision
    )
}

fn folded(text: &str) -> String {
    text.nfkc().collect::<String>().to_lowercase()
}

impl MemoryRuntime {
    pub(crate) async fn run(&self, args: Value) -> ToolResult {
        let command = MemoryCommand::parse(args).map_err(|issue| Error::invalid(issue.to_string()));
        match command {
            Ok(command) => self.command(command).await.unwrap_or_else(failed),
            Err(error) => failed(error),
        }
    }

    pub(crate) async fn save_finished(&self, value: Value) -> ToolResult {
        self.finished(value).await.unwrap_or_else(failed)
    }

    async fn finished(&self, value: Value) -> Result<ToolResult> {
        let candidates = parse_candidates(value)?;
        if candidates.is_empty() {
            return Ok(ToolResult::ok("No memory changes.".to_owned()));
        }
        if !self.may_write().await {
            return Err(Error::invalid(
                "Memory capture is disabled by the current write policy.",
            ));
        }
        self.command(MemoryCommand::Reconcile {
            save: candidates,
            forget: Vec::new(),
        })
        .await
    }

    pub(crate) async fn may_write(&self) -> bool {
        match &self.options.automatic_write {
            Some(gate) => gate().await,
            None => true,
        }
    }

    pub(crate) fn draft(
        &self,
        candidate: MemoryCandidate,
        sources: &[MemoryEvidence],
    ) -> Result<MemoryWrite> {
        let options = &self.options;
        let evidence = validate_evidence(&candidate, sources, &options.system, &options.secrets)?;
        Ok(MemoryWrite {
            key: candidate.key,
            kind: candidate.kind,
            summary: candidate.summary,
            content: candidate.content,
            reason: candidate.reason,
            cues: candidate.cues,
            topics: candidate.topics,
            applies_when: candidate.applies_when,
            dictionary: candidate.dictionary,
            priority: candidate.priority,
            sources: evidence,
            expires_at: candidate.expires_at,
            expected_revision: Some(candidate.expected_revision),
        })
    }

    pub(crate) fn drafts(
        &self,
        candidates: Vec<MemoryCandidate>,
        sources: &[MemoryEvidence],
    ) -> Result<Vec<MemoryWrite>> {
        candidates
            .into_iter()
            .map(|c| self.draft(c, sources))
            .collect()
    }

    async fn command(&self, command: MemoryCommand) -> Result<ToolResult> {
        let options = &self.options;
        let messages = (options.messages)();
        let sources = || memory_sources(&messages, &options.session_id);
        match command {
            MemoryCommand::Sources => Ok(answer(self.shown_sources(&sources()), None)),
            MemoryCommand::Save(candidate) => {
                let write = self.draft(*candidate, &sources())?;
                let record = options.port.put(write).await?;
                let output = format!(
                    "Saved memory {}, revision {}.\n\n{}",
                    record.id,
                    record.revision,
                    memory_body(&record)
                );
                Ok(answer(
                    output,
                    Some(vec![reference(&record, MemoryLevel::Full)]),
                ))
            }
            MemoryCommand::Reconcile { save, forget } => {
                let save = self.drafts(save, &sources())?;
                let change = MemoryReconciliation { save, forget };
                let result = options.port.reconcile(change).await?;
                let mut output = vec!["Memory changes committed atomically.".to_owned()];
                output.extend(result.forgotten.iter().map(forgot));
                output.extend(result.saved.iter().map(memory_body));
                let forgotten = result.forgotten.iter();
                let references = forgotten
                    .map(|record| reference(record, MemoryLevel::Invalidated))
                    .chain(result.saved.iter().map(|r| reference(r, MemoryLevel::Full)))
                    .collect();
                Ok(answer(output.join("\n\n"), Some(references)))
            }
            MemoryCommand::Forget(target) => {
                let record = options
                    .port
                    .forget(&target.id, target.expected_revision)
                    .await?;
                let references = vec![reference(&record, MemoryLevel::Invalidated)];
                Ok(answer(forgot(&record), Some(references)))
            }
            MemoryCommand::Topics { cursor } => {
                Ok(topics(&options.port.list().await?, start(cursor)))
            }
            MemoryCommand::Read { ids } => read_memories(
                &options.port.list().await?,
                &ids,
                &messages,
                &options.session_id,
                &options.system,
            ),
            MemoryCommand::List {
                kind,
                topic,
                query,
                cursor,
            } => {
                let records = options.port.list().await?;
                let query = query.map(|query| folded(&query)).unwrap_or_default();
                let matching: Vec<&MemoryRecord> = records
                    .iter()
                    .filter(|record| {
                        memory_active(record)
                            && kind.as_ref().is_none_or(|kind| record.kind == *kind)
                            && topic
                                .as_ref()
                                .is_none_or(|topic| record_topics(record).contains(&topic.as_str()))
                            && (query.is_empty()
                                || [&record.key, &record.summary]
                                    .into_iter()
                                    .chain(&record.cues)
                                    .any(|value| folded(value).contains(&query)))
                    })
                    .collect();
                Ok(listed(&matching, start(cursor)))
            }
        }
    }

    fn shown_sources(&self, sources: &[MemoryEvidence]) -> String {
        let shown = sources[sources.len().saturating_sub(PAGE_SIZE)..]
            .iter()
            .map(|source| {
                // Redacted before the cut, so no secret is left half visible at the end.
                let safe = safe_memory_text(&source.quote, &self.options.secrets);
                markdown_data(
                    "Memory source",
                    &[
                        ("Role", Some(source.role.as_str().to_owned())),
                        ("Reference", Some(source.reference.clone())),
                        ("Source digest", Some(source.digest.clone())),
                    ],
                    utf16::head(&safe, SOURCE_QUOTE_UNITS),
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        if shown.is_empty() {
            "No eligible sources.".to_owned()
        } else {
            shown
        }
    }
}

fn start(cursor: Option<u64>) -> usize {
    usize::try_from(cursor.unwrap_or(0)).unwrap_or(usize::MAX)
}

fn topics(records: &[MemoryRecord], cursor: usize) -> ToolResult {
    let topics = memory_topics(records);
    let lines: Vec<String> = topics
        .iter()
        .skip(cursor)
        .take(PAGE_SIZE)
        .map(|(topic, count)| topic_line(topic, *count))
        .collect();
    let next = cursor.saturating_add(lines.len());
    let end = if next < topics.len() {
        format!("Next cursor: {next}.")
    } else {
        "End of topic directory.".to_owned()
    };
    let output = format!("{} topics. {end}\n\n{}", topics.len(), lines.join("\n"));
    let complete = cursor == 0 && lines.len() == topics.len();
    answer(output, complete.then(|| vec![catalog_reference(records)]))
}

fn listed(matching: &[&MemoryRecord], cursor: usize) -> ToolResult {
    let selected: Vec<&MemoryRecord> = matching
        .iter()
        .skip(cursor)
        .take(PAGE_SIZE)
        .copied()
        .collect();
    let next = cursor.saturating_add(selected.len());
    let end = if next < matching.len() {
        format!("Next cursor: {next}.")
    } else {
        "End of directory.".to_owned()
    };
    let lines: Vec<String> = selected.iter().map(|record| memory_index(record)).collect();
    let output = format!(
        "{} matching records. {end}\n\n{}",
        matching.len(),
        lines.join("\n")
    );
    let references = selected
        .iter()
        .map(|r| reference(r, MemoryLevel::Index))
        .collect();
    answer(output, Some(references))
}
