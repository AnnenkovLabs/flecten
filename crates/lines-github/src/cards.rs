//! Atlas cards that carry a pull request: linked when a line opens one, moved to done when it merges.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_atlas::{Atlas, CardInput, Space};
use fl_base::{Abort, Result, time};
use fl_proto_services::atlas::{
    AtlasCard, AtlasColumnRole, AtlasPullRequest, AtlasPullState, LocalAtlasSpace,
};

use crate::hub::Hub;
use crate::schemas::Pull;

const SCAN: Duration = Duration::from_secs(60);
const WRITE: Duration = Duration::from_secs(20);

/// A card with what saving it needs.
struct Found {
    space: Arc<Space>,
    board: String,
    done: Option<String>,
    card: AtlasCard,
}

async fn cards_of(space: &Arc<Space>, signal: &Abort, found: &mut Vec<Found>) -> Result<()> {
    let mut names: Vec<String> = match std::fs::read_dir(space.root().join("boards")) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect(),
        Err(_) => return Ok(()),
    };
    names.sort();
    for name in names {
        // A folder that is no board is passed over.
        let Ok(board) = space.board(&format!("boards/{name}"), signal).await else {
            continue;
        };
        let done = board
            .meta
            .columns
            .iter()
            .find(|c| c.role == AtlasColumnRole::Done)
            .map(|c| c.id.clone());
        for card in board.cards {
            found.push(Found {
                space: space.clone(),
                board: board.path.clone(),
                done: done.clone(),
                card,
            });
        }
    }
    Ok(())
}

async fn save(found: &Found, card: AtlasCard) -> Result<()> {
    let signal = Abort::timeout(WRITE);
    let input = CardInput::Whole(Box::new(card));
    found.space.card(&found.board, input, None, &signal).await?;
    Ok(())
}

impl Hub {
    async fn cards(&self) -> Result<Vec<Found>> {
        let signal = Abort::timeout(SCAN);
        let projects: HashSet<String> = self
            .owners(false)
            .await?
            .into_values()
            .map(|owner| owner.project)
            .collect();
        let mut spaces = vec![
            self.home()?
                .options
                .atlas
                .space(Some(LocalAtlasSpace::Personal))?,
        ];
        for project in projects {
            let path = Path::new(&project);
            spaces.push(Atlas::new(path, Some(path))?.space(Some(LocalAtlasSpace::Project))?);
        }
        let mut found = Vec::new();
        for space in &spaces {
            cards_of(space, &signal, &mut found).await?;
        }
        Ok(found)
    }

    /// A line opened a pull request from a task: the card of that session shows it.
    pub(crate) async fn link_card(
        &self,
        repo: &str,
        number: i64,
        url: &str,
        session: &str,
    ) -> Result<()> {
        for found in self.cards().await? {
            if found.card.session_id.as_deref() == Some(session)
                && found.card.pull_request.is_none()
            {
                let mut card = found.card.clone();
                card.pull_request = Some(AtlasPullRequest {
                    repo: repo.to_owned(),
                    number,
                    url: url.to_owned(),
                    state: AtlasPullState::Open,
                });
                save(&found, card).await?;
            }
        }
        Ok(())
    }

    /// Linked open pull requests: a merge moves the card to the first done column, a close only says
    /// so.
    pub(crate) async fn poll_cards(&self) -> Result<()> {
        for found in self.cards().await? {
            let Some(link) = &found.card.pull_request else {
                continue;
            };
            if link.state != AtlasPullState::Open {
                continue;
            }
            let path = format!("/repos/{}/pulls/{}", link.repo, link.number);
            let Ok(Some(pull)) = self.get::<Pull>(&link.repo, &path).await else {
                continue;
            };
            if pull.state == "open" {
                continue;
            }
            let merged = pull.merged_at.is_some_and(|at| !at.is_empty());
            let day = time::local_date(time::now_ms());
            let note = match merged {
                true => format!("Merged in {} on {day}.", link.url),
                false => format!("Closed without merging on {day}."),
            };
            let mut card = found.card.clone();
            if merged && let Some(done) = &found.done {
                card.status = done.clone();
            }
            card.description = match card.description.is_empty() {
                true => note,
                false => format!("{}\n\n{note}", card.description),
            };
            card.pull_request = Some(AtlasPullRequest {
                state: match merged {
                    true => AtlasPullState::Merged,
                    false => AtlasPullState::Closed,
                },
                ..link.clone()
            });
            save(&found, card).await?;
        }
        Ok(())
    }
}
