//! Back into the folder the chat left, only when nothing has changed there since.

use std::path::{Path, PathBuf};

use fl_base::Result;
use fl_proto_services::moves::{MoveLeft, MovePlace};

use crate::fetch::{branch_free, descends, fetch_code};
use crate::folder_state::{head, head_ref, merging, open_folder, root_commit};
use crate::mark::Mark;
use crate::plan::{At, LandContext, Plan, before_snapshot, journal_of};
use crate::snapshot::{present, snapshot};

pub(crate) async fn returned(
    ctx: &LandContext,
    mark: &Mark,
    left: &MoveLeft,
) -> Result<Option<Plan>> {
    let code = ctx.code()?;
    let (tip, work) = (&code.tip, &code.work);
    // The branch this copy of the work was on may have another name here.
    let branch = match &mark.kept.renamed {
        Some(renamed) if renamed.from == code.branch => Some(renamed.to.clone()),
        _ => code.branch.clone(),
    };
    let folder = open_folder(Path::new(&left.folder), &ctx.scratch, &ctx.abort).await?;
    let root = root_commit(&folder).await?;
    if folder.own {
        let at = head(&folder).await?.unwrap_or_else(|| root.clone());
        if at != left.tip || merging(&folder).await? {
            return Ok(None);
        }
    }
    let mut carried = mark.kept.carried.clone().unwrap_or_default();
    carried.retain(|path| folder.top.join(path).exists());
    let current = snapshot(&folder, &ctx.scratch.join("current"), &carried).await?;
    if current.work != left.tree {
        return Ok(None);
    }
    fetch_code(&folder, ctx).await?;
    // Histories are compared when both sides have one; without it only the files travel.
    if folder.own && *tip != root {
        if left.tip != root && !descends(&folder, &left.tip, tip).await? {
            return Ok(None);
        }
        if let Some(branch) = &branch
            && head_ref(&folder).await? != Some(format!("refs/heads/{branch}"))
            && !branch_free(&folder, branch, tip).await?
        {
            return Ok(None);
        }
    }
    // An ignored file that did not leave with the chat and differs here was changed here.
    let plain = snapshot(&folder, &ctx.scratch.join("plain"), &[]).await?;
    for path in present(&folder, &plain.work, work).await? {
        if carried.contains(&path) {
            continue;
        }
        let here = folder.git.line(&["hash-object", "--", &path]).await?;
        if here
            != folder
                .git
                .line(&["rev-parse", &format!("{work}:{path}")])
                .await?
        {
            return Ok(None);
        }
    }
    let before = before_snapshot(&folder, ctx).await?;
    let at = At {
        folder: PathBuf::from(&left.folder),
        cwd: ctx.cwd.clone(),
        made: false,
    };
    Ok(Some(
        journal_of(folder, ctx, MovePlace::Returned, at, branch, before).await?,
    ))
}
