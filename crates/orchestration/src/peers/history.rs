//! Which chat changed a file or a folder, when and why.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use fl_base::markdown::{markdown_data, markdown_value};
use fl_base::redact::redact;
use fl_base::strings::lossy;
use fl_base::time::{now_ms, parse_iso};
use fl_base::{Error, Result, utf16};
use fl_checkpoints::hash_bytes;
use fl_events::storage::SessionSummary;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_events::{RunStopReason, ToolResult};
use fl_ports::HistoryQuery;
use fl_text::DiffResult;
use indexmap::{IndexMap, IndexSet};

use super::edits::{
    Edit, Unowned, attribute_lines, change_of, commits_of, last_commits, recorded_edits, runs,
};
use super::known::KnownChats;
use super::service::PeerDeps;
use super::{HOUR, first_line};

const CHANGES_LIMIT: usize = 12_000;
const LINES_LIMIT: u32 = 2_000;
pub(super) const OUTSIDE: &str =
    "changed outside Flecten, by the user or another program, or before the kept checkpoints";

/// Line numbers as short ranges: 1-3, 7.
fn ranges(lines: &[u32]) -> String {
    let short = |(from, to): (u32, u32)| match from == to {
        true => from.to_string(),
        false => format!("{from}-{to}"),
    };
    runs(lines)
        .into_iter()
        .map(short)
        .collect::<Vec<_>>()
        .join(", ")
}

fn commit_section(commits: Vec<String>) -> Option<String> {
    let lines: String = commits
        .iter()
        .map(|commit| format!("\n- {commit}"))
        .collect();
    (!lines.is_empty()).then(|| format!("Commits:{lines}"))
}

/// One lookup for the chat that asks.
pub(super) struct Lookup<'a> {
    deps: &'a PeerDeps,
    chat: &'a str,
    pub(super) query: &'a HistoryQuery,
    /// Chats that lead the asking one or are led by it.
    family: HashSet<String>,
    pub(super) chats: KnownChats,
    pub(super) edits: Vec<Arc<Edit>>,
    /// Other chats the reader can write to, with their titles.
    reachable: IndexMap<String, String>,
}

/// The history that `query` asks for.
pub(super) async fn file_history(
    deps: &PeerDeps,
    family: HashSet<String>,
    chat: &str,
    query: &HistoryQuery,
) -> Result<ToolResult> {
    let path = query.path.as_str();
    let at = |file: &str| match file {
        "" => query.folder.clone(),
        file => query.folder.join(file),
    };
    let info = tokio::fs::metadata(at(path)).await.ok();
    let under = |file: &str| {
        path.is_empty()
            || file
                .strip_prefix(path)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let mut edits = recorded_edits(&deps.cwd, &under).await?;
    let folder = match &info {
        Some(info) => info.is_dir(),
        None => edits.iter().any(|edit| edit.file.path != path),
    };
    let mut allowed = HashMap::from([(path.to_owned(), (query.readable)(at(path)).await)]);
    for edit in &edits {
        let file = &edit.file.path;
        if !allowed.contains_key(file) {
            allowed.insert(file.clone(), (query.readable)(at(file)).await);
        }
    }
    if !folder && !allowed[path] {
        let error = "Reading this file is not allowed, so its history is not shown.";
        return Err(Error::invalid(error));
    }
    edits.retain(|edit| allowed[&edit.file.path]);
    let chats = KnownChats::load(Arc::clone(&deps.logs), &edits).await?;
    let reachable = IndexMap::new();
    let lookup = Lookup {
        deps,
        chat,
        query,
        family,
        chats,
        edits,
        reachable,
    };
    if folder {
        return Ok(lookup.folder());
    }
    let current = match info {
        Some(_) => Some(
            tokio::fs::read(at(path))
                .await
                .map_err(|error| Error::file("read", &at(path), error))?,
        ),
        None => None,
    };
    query.signal.check()?;
    match query.line {
        Some(from) => lookup.lines(current, from).await,
        None => lookup.changes(current).await,
    }
}

impl Lookup<'_> {
    fn title(&self, chat: &str) -> String {
        let title = self.chats.summary(chat).map(|chat| chat.title.as_str());
        markdown_value(&redact(title.unwrap_or("a chat that is not saved")))
    }

    pub(super) fn who(&self, chat: &str) -> String {
        let id = if chat.is_empty() { "none" } else { chat };
        let own = if chat == self.chat { ", this chat" } else { "" };
        format!("{} (chatId: {id}){own}", self.title(chat))
    }

    pub(super) fn state(&mut self, chat: &str) -> String {
        let Some(summary) = self.chats.summary(chat) else {
            return "unknown".to_owned();
        };
        let busy = self.deps.pool.busy(chat);
        let recent = busy || recent(summary);
        let state = match busy {
            true => "working now".to_owned(),
            false => format!("last active {}", summary.updated_at),
        };
        let stopped = summary.stop_reason == Some(RunStopReason::Stopped);
        if chat != self.chat && recent && !stopped && !self.family.contains(chat) {
            self.reachable.insert(chat.to_owned(), self.title(chat));
        }
        state
    }

    /// Who else wrote the file while the command behind the change ran.
    pub(super) fn uncertain(&self, edit: &Edit) -> Option<String> {
        let chat = self.chats.chat_of(edit);
        let others: IndexSet<&str> = self
            .edits
            .iter()
            .filter(|other| edit.overlaps(other))
            .map(|other| self.chats.chat_of(other))
            .filter(|other| *other != chat)
            .collect();
        let names: Vec<String> = others.into_iter().map(|chat| self.who(chat)).collect();
        (!names.is_empty()).then(|| {
            let names = names.join(" and ");
            format!("attribution uncertain: {names} wrote this file while the command ran")
        })
    }

    async fn describe(&mut self, edit: &Arc<Edit>, change: Option<&DiffResult>) -> String {
        let chat = self.chats.chat_of(edit).to_owned();
        let made = &edit.checkpoint;
        let command = made
            .command
            .as_deref()
            .filter(|command| !command.is_empty());
        let running = command.map(|command| format!(" running {}", first_line(command)));
        let open = if made.finalized_at.is_none() {
            ", still in progress"
        } else {
            ""
        };
        let mut lines = vec![
            format!("- chat: {}", self.who(&chat)),
            format!("  - state: {}", self.state(&chat)),
            format!(
                "  - changed: {} by {}{}{open}",
                made.created_at,
                made.tool,
                running.unwrap_or_default()
            ),
        ];
        lines.extend(change.map(|change| format!("  - lines: +{} -{}", change.add, change.del)));
        lines.extend(
            self.chats
                .request(edit)
                .await
                .map(|asked| format!("  - request: {asked}")),
        );
        lines.extend(edit.branch.as_ref().map(|branch| {
            format!("  - in the worktree on branch {branch}, not in this checkout yet")
        }));
        lines.extend(self.uncertain(edit).map(|doubt| format!("  - {doubt}")));
        lines.join("\n")
    }

    pub(super) fn done(&self, mut sections: Vec<String>) -> ToolResult {
        if !self.reachable.is_empty() {
            let chats = self
                .reachable
                .iter()
                .map(|(id, name)| format!("{name} (chatId: {id})"));
            let chats = chats.collect::<Vec<_>>().join(", ");
            sections.push(format!(
                "Next: write to {chats} with message_another_chat before changing its uncommitted work."
            ));
        }
        let reference = Some("checkpoints".to_owned());
        let provenance = Some(Provenance {
            source: UntrustedSource::File,
            reference,
        });
        ToolResult {
            provenance,
            ..ToolResult::ok(sections.join("\n\n"))
        }
    }

    pub(super) fn shown(&self) -> String {
        markdown_value(if self.query.path.is_empty() {
            "."
        } else {
            &self.query.path
        })
    }

    async fn lines(mut self, current: Option<Vec<u8>>, from: u32) -> Result<ToolResult> {
        let (path, folder) = (self.query.path.clone(), PathBuf::from(&self.query.folder));
        let Some(current) = current else {
            return Err(Error::invalid(format!("There is no file {path}.")));
        };
        let total = lossy(current.clone()).lines().count() as u32;
        let last = from.saturating_add(LINES_LIMIT - 1);
        let to = self.query.end_line.unwrap_or(from).min(total).min(last);
        if from > to {
            return Err(Error::invalid(format!("{path} has {total} lines.")));
        }
        let lines: Vec<u32> = (from..=to).collect();
        let mut sections = vec![format!(
            "# Who wrote lines {} of {}",
            ranges(&lines),
            self.shown()
        )];
        let found = attribute_lines(current, lines, self.edits.clone()).await?;
        for (edit, own) in found.owned {
            let change = change_of(&edit).await;
            let about = self.describe(&edit, change.as_ref()).await;
            sections.push(format!("Lines {}:\n{about}", ranges(&own)));
        }
        if !found.rest.is_empty() {
            let why = match found.reason {
                Unowned::Differs => format!(
                    "the file differs from what every recorded change left, so it was {OUTSIDE}; who wrote these lines cannot be told from the checkpoints"
                ),
                Unowned::Large => "the file is too large to follow line by line".to_owned(),
                Unowned::Older => format!(
                    "no recorded change wrote them: they are older than what chats recorded, or were {OUTSIDE}"
                ),
            };
            sections.push(format!("Lines {}: {why}.", ranges(&found.rest)));
            sections.extend(commit_section(
                commits_of(&folder, &path, &found.rest).await,
            ));
        }
        Ok(self.done(sections))
    }

    /// Whether finished changes were recorded and none of them left the content `known`.
    fn outside(&self, known: Option<String>) -> bool {
        let mut finished = self
            .edits
            .iter()
            .filter(|edit| edit.checkpoint.finalized_at.is_some())
            .peekable();
        finished.peek().is_some() && finished.all(|edit| edit.file.after_hash != known)
    }

    async fn changes(mut self, current: Option<Vec<u8>>) -> Result<ToolResult> {
        let (path, folder) = (self.query.path.clone(), PathBuf::from(&self.query.folder));
        let shown = self.shown();
        let commits = || async { commit_section(last_commits(&folder, &path).await) };
        if self.edits.is_empty() {
            let mut sections = vec![format!(
                "No chat recorded a change to {shown}: whatever changed it was {OUTSIDE}."
            )];
            sections.extend(commits().await);
            return Ok(self.done(sections));
        }
        let outside = self.outside(current.map(|current| hash_bytes(&current)));
        let mut sections = vec![format!("# Changes to {shown}, newest first")];
        if outside {
            sections.push(format!(
                "Its current content is not what any recorded change left: since then it was {OUTSIDE}."
            ));
        }
        let mut budget = CHANGES_LIMIT;
        let limit = self.query.limit;
        for edit in self.edits.iter().take(limit).cloned().collect::<Vec<_>>() {
            self.query.signal.check()?;
            let change = change_of(&edit).await;
            sections.push(self.describe(&edit, change.as_ref()).await);
            let text = change.filter(|_| self.query.show_changes);
            let text = text
                .map(|change| change.unified_lines().join("\n"))
                .unwrap_or_default();
            if text.is_empty() {
                continue;
            }
            let length = utf16::len(&text);
            sections.push(if length > budget {
                "This diff does not fit. Ask with a smaller limit, or read the file.".to_owned()
            } else {
                markdown_data("Diff", &[], &text)
            });
            budget = budget.saturating_sub(length);
        }
        if let Some(older) = self
            .edits
            .len()
            .checked_sub(limit)
            .filter(|older| *older > 0)
        {
            sections.push(format!("{older} older changes are not shown."));
        }
        if outside {
            sections.extend(commits().await);
        }
        Ok(self.done(sections))
    }
}

/// Whether the chat was active in the last hour.
pub(super) fn recent(chat: &SessionSummary) -> bool {
    parse_iso(&chat.updated_at).is_some_and(|at| now_ms() - at <= HOUR)
}
