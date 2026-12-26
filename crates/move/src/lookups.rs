//! The commands that only read: `look`, `commits` and `known`.

use std::sync::Arc;

use fl_base::{Abort, Result};
use fl_ports::{MoveHost, Reply, reply};
use fl_proto_services::moves::{MoveErrorCode, MoveMarkState};
use serde_json::json;

use crate::folder_state::{find_repo, head};
use crate::handlers::{LOOKUP, MAX_COMMITS, check, is_commit, sandboxes, summary};
use crate::inputs::{Known, Session};
use crate::look::look_at;
use crate::mark::read_mark;
use crate::pack::known_commits;
use crate::settle::work_folder;

pub(crate) async fn look(host: Arc<dyn MoveHost>, input: Session) -> Result<Reply> {
    let cwd = host.cwd();
    let id = input.session_id;
    let title = summary(&cwd, &id).await?.title;
    let mark = read_mark(&cwd, &id)?;
    let mut problems = Vec::new();
    if host.is_lines_home()
        || mark.is_some_and(|mark| mark.kept.mark.state != MoveMarkState::Arrived)
    {
        problems.push(MoveErrorCode::Fixed);
    }
    if host.is_working(&id) {
        problems.push(MoveErrorCode::Busy);
    }
    let folder = work_folder(&sandboxes(&host).await?, &cwd, &id);
    let look = look_at(host.as_ref(), &folder, &id, title, problems).await?;
    reply(json!({ "look": look }))
}

pub(crate) async fn commits(host: Arc<dyn MoveHost>, input: Session) -> Result<Reply> {
    let cwd = host.cwd();
    summary(&cwd, &input.session_id).await?;
    let folder = work_folder(&sandboxes(&host).await?, &cwd, &input.session_id);
    let repo = find_repo(&folder, &Abort::timeout(LOOKUP)).await?;
    let mut commits = Vec::new();
    if let Some(repo) = repo
        && head(&repo).await?.is_some()
    {
        let limit = format!("--max-count={MAX_COMMITS}");
        let listed = repo.git.run(&["rev-list", &limit, "HEAD"]).await?;
        commits.extend(listed.lines().map(str::to_owned));
    }
    reply(json!({ "commits": commits }))
}

pub(crate) async fn known(host: Arc<dyn MoveHost>, input: Known) -> Result<Reply> {
    let commits = input.commits;
    check(
        commits.len() <= MAX_COMMITS && commits.iter().all(|id| is_commit(id)),
        "commits",
    )?;
    let known = match find_repo(&host.cwd(), &Abort::timeout(LOOKUP)).await? {
        Some(repo) => known_commits(&repo, &commits).await?,
        None => Vec::new(),
    };
    reply(json!({ "known": known }))
}
