//! The `atlas` tool: its checked arguments in, the text for the model out.

use std::path::PathBuf;

use fl_base::{Abort, BoxFuture, Result, utf16};
use fl_ports::AtlasAccess;
use fl_proto_services::atlas::{AtlasBoard, AtlasKind, LocalAtlasSpace};
use serde::Deserialize;
use serde_json::Value;

use crate::atlas::Atlas;
use crate::boards::card_location;
use crate::card::{AgentCard, CardInput};
use crate::files::{checked_path, revision, text};
use crate::space_write::WriteResult;

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "lowercase")]
enum Operation {
    List,
    Read {
        space: Option<LocalAtlasSpace>,
        path: String,
    },
    Search {
        space: Option<LocalAtlasSpace>,
        query: String,
        limit: Option<usize>,
    },
    Write {
        space: Option<LocalAtlasSpace>,
        path: String,
        text: String,
        summary: String,
    },
    Card {
        space: Option<LocalAtlasSpace>,
        board: String,
        #[serde(flatten)]
        card: AgentCard,
    },
}

const CARD_TEXT_LIMIT: usize = 500;

fn board_markdown(board: &AtlasBoard) -> String {
    let mut lines = vec![format!("# {}", board.meta.name)];
    for column in &board.meta.columns {
        lines.push(String::new());
        lines.push(format!("## {} ({})", column.title, column.id));
        for card in board.cards.iter().filter(|card| card.status == column.id) {
            let milestone = card.milestone.as_deref().filter(|text| !text.is_empty());
            lines.push(format!(
                "- {}: {} (priority: {}, milestone: {}, session: {})",
                card.id,
                card.title,
                card.priority.as_str(),
                milestone.unwrap_or("none"),
                card.session_id.as_deref().unwrap_or("none"),
            ));
            let description = utf16::head(&card.description, CARD_TEXT_LIMIT).trim_end();
            if !description.is_empty() {
                lines.push(format!("  {}", description.replace('\n', "\n  ")));
            }
        }
    }
    if !board.damaged.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "Card files that could not be read, in cards/: {}.",
            board.damaged.join(", ")
        ));
    }
    lines.join("\n")
}

impl Atlas {
    async fn operate(&self, args: Value, session_id: &str, signal: &Abort) -> Result<String> {
        let operation: Operation = fl_base::json::read(args)?;
        match operation {
            Operation::List => {
                let catalogs = self.catalogs(None, signal).await?;
                let spaces: Vec<_> = catalogs
                    .iter()
                    .map(|catalog| {
                        let mut lines = vec![format!("## {}", catalog.space.as_str())];
                        lines.extend(catalog.entries.iter().map(|entry| {
                            let kind = entry
                                .page_type
                                .map_or(entry.kind.as_str(), |kind| kind.as_str());
                            let parts = [
                                entry.path.as_str(),
                                &entry.title,
                                kind,
                                entry.status.as_deref().unwrap_or(""),
                            ];
                            let parts: Vec<_> =
                                parts.into_iter().filter(|part| !part.is_empty()).collect();
                            format!("- {}", parts.join(" | "))
                        }));
                        lines.join("\n")
                    })
                    .collect();
                Ok(spaces.join("\n\n"))
            }
            Operation::Search {
                space,
                query,
                limit,
            } => {
                let hits = self.search(&query, space, limit, signal).await?;
                let lines: Vec<_> = hits
                    .iter()
                    .map(|hit| {
                        format!(
                            "- {} {}:{} ({}) {}",
                            hit.space.as_str(),
                            hit.path,
                            hit.line,
                            hit.title,
                            hit.excerpt
                        )
                    })
                    .collect();
                Ok(match lines.is_empty() {
                    true => "No matches.".to_owned(),
                    false => lines.join("\n"),
                })
            }
            Operation::Read { space, path } => {
                let target = self.space(space)?;
                if card_location(&path).is_some() {
                    let card = text(&checked_path(target.root(), Some(&path))?)?;
                    target.saw(session_id, &path, &revision(&card));
                    return Ok(card);
                }
                let catalog = target.catalog(signal).await?;
                let board = catalog
                    .entries
                    .iter()
                    .any(|entry| entry.path == path && entry.kind == AtlasKind::Board);
                if board {
                    return Ok(board_markdown(&target.board(&path, signal).await?));
                }
                let document = target.read(&path, signal).await?;
                target.saw(session_id, &path, &document.revision);
                Ok(document.text)
            }
            Operation::Write {
                space,
                path,
                text,
                summary,
            } => {
                let result = self
                    .space(space)?
                    .agent_write(&path, &text, session_id, &summary, signal)
                    .await?;
                Ok(match result {
                    WriteResult::Proposed(proposal) => {
                        format!("The user will review proposal {} for {path}.", proposal.id)
                    }
                    WriteResult::Saved { revision } => {
                        format!("Saved {path} at revision {revision}.")
                    }
                })
            }
            Operation::Card { space, board, card } => {
                let saved = self
                    .space(space)?
                    .card(&board, CardInput::Partial(card), Some(session_id), signal)
                    .await?;
                Ok(format!(
                    "Saved card {} at revision {}.",
                    saved.id, saved.revision
                ))
            }
        }
    }
}

impl AtlasAccess for Atlas {
    fn execute(
        &self,
        args: Value,
        session_id: &str,
        signal: Abort,
    ) -> BoxFuture<'static, Result<String>> {
        let atlas = self.handle();
        let session_id = session_id.to_owned();
        Box::pin(async move { atlas.operate(args, &session_id, &signal).await })
    }

    fn mentions(&self, prompt: &str, signal: Abort) -> BoxFuture<'static, Result<Vec<PathBuf>>> {
        let atlas = self.handle();
        let prompt = prompt.to_owned();
        Box::pin(async move { atlas.mentioned(&prompt, &signal).await })
    }
}
