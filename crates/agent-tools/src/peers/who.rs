//! `who_changed_file`: which chat made the edits of a file, so agents can agree before touching it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::Result;
use fl_base::paths::{canonical_path, relative_posix, resolve};
use fl_ports::{HistoryQuery, Readable, Tool, ToolContext};
use fl_tool_util::{SearchContext, can_read_search_path, is_inside, resolve_tool_path};
use serde::Deserialize;

use super::peers_of;
use crate::app_tool::{fail, tool as app_tool};
use crate::host::AgentHost;

const DEFAULT_LIMIT: usize = 10;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Who {
    path: String,
    line: Option<u32>,
    end_line: Option<u32>,
    limit: Option<usize>,
    show_changes: Option<bool>,
}

/// The same checks `read` passes, also for a file that no longer exists.
fn readable(context: &ToolContext) -> Readable {
    let context = context.clone();
    Arc::new(move |path: PathBuf| {
        let context = context.clone();
        Box::pin(async move {
            if Path::exists(&path) {
                let search = SearchContext::from(&context);
                return can_read_search_path(&search, &path, "who_changed_file").await;
            }
            match context.current_boundary().sandbox {
                Some(sandbox) => sandbox.check_read(&path).await.allowed,
                None => true,
            }
        })
    })
}

pub(super) fn tool(host: &Arc<AgentHost>) -> Result<Arc<dyn Tool>> {
    Ok(app_tool(
        host,
        fl_base::schema!("tools/who_changed_file.json"),
        |host, args: Who, context| async move {
            let peers = peers_of(&host, "File history is unavailable in this runtime.")?;
            let absolute = resolve_tool_path(&context.cwd, &args.path);
            // A chat in a worktree may name a file of the project by its full path.
            let folder = [&*context.cwd, peers.project()]
                .into_iter()
                .find(|root| is_inside(root, &absolute, &[]))
                .map(Path::to_path_buf);
            let Some(folder) = folder else {
                return fail("who_changed_file covers only files of this project.");
            };
            let query = HistoryQuery {
                path: relative_posix(&resolve(&folder), &absolute)
                    .or_else(|| {
                        let real = |path: &Path| canonical_path(path).ok();
                        relative_posix(&real(&folder)?, &real(&absolute)?)
                    })
                    .unwrap_or_default(),
                folder,
                line: args.line,
                end_line: args.end_line,
                limit: args.limit.unwrap_or(DEFAULT_LIMIT),
                show_changes: args.show_changes.unwrap_or(false),
                readable: readable(&context),
                signal: context.signal.clone(),
            };
            Ok(peers.history(context.owner_session(), query).await)
        },
    )?
    .reads()
    .shared())
}
