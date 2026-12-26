//! The commits of the folder a chat leaves, as they are at one moment.

use std::fs;
use std::path::Path;

use fl_base::{Error, Result};
use fl_proto_services::moves::{MoveErrorCode, MoveGit, MoveLeft};
use url::Url;

use crate::error::{failed, move_error};
use crate::folder_state::{Folder, head, head_ref, merging, root_commit};
use crate::inspect::{check_submodules, includable};
use crate::lfs::check_lfs;
use crate::pack::{PackInput, known_commits, refs_of};
use crate::snapshot::snapshot;

fn without_credentials(origin: &str) -> String {
    let Ok(mut url) = Url::parse(origin) else {
        return origin.to_owned();
    };
    if url.password().is_none() && url.username().is_empty() {
        return origin.to_owned();
    }
    // The setters fail only for addresses that cannot hold credentials.
    let _ = url.set_password(None);
    if url.scheme() != "ssh" {
        let _ = url.set_username("");
    }
    url.into()
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to).map_err(|error| Error::file("rename", from, error))
}

pub(crate) async fn pack_repository(
    input: &PackInput,
    folder: &Folder,
    prefix: String,
) -> Result<(MoveGit, MoveLeft)> {
    let scratch = input.dir.join("scratch");
    let allowed = match input.include.is_empty() {
        true => Vec::new(),
        false => includable(folder).await?,
    };
    if let Some(stray) = input.include.iter().find(|path| !allowed.contains(path)) {
        return Err(failed(format!(
            "{stray} is not a file the project lets travel."
        )));
    }
    if folder.own && merging(folder).await? {
        let message = "A merge, rebase or unresolved conflict is under way.";
        return Err(move_error(MoveErrorCode::Merge, message));
    }
    let refs = refs_of(&input.move_id);
    let file = input.dir.join("code.bundle");
    let partial = input.dir.join("code.bundle.tmp");
    let git = &folder.git;
    for attempt in 0..2 {
        input.abort.check()?;
        let before = head(folder).await?;
        let snap = snapshot(folder, &scratch.join("index"), &input.include).await?;
        let tip = match &before {
            Some(tip) => tip.clone(),
            None => root_commit(folder).await?,
        };
        let submodules = folder.own && check_submodules(folder, Some(&snap.index_file)).await?;
        let known = known_commits(folder, &input.known).await?;
        check_lfs(folder, known.first().map(String::as_str), &snap.work).await?;
        let index = match folder.own {
            true => snap.index.clone(),
            false => git.line(&["rev-parse", &format!("{tip}^{{tree}}")]).await?,
        };
        let work = git
            .line(&["commit-tree", &snap.work, "-p", &tip, "-m", "flecten: work"])
            .await?;
        let staged = git
            .line(&["commit-tree", &index, "-p", &tip, "-m", "flecten: index"])
            .await?;
        let commits = [("tip", &tip), ("work", &work), ("index", &staged)];
        let names: Vec<String> = commits
            .iter()
            .map(|(name, _)| format!("{refs}/{name}"))
            .collect();
        let bundled = async {
            for (name, (_, commit)) in names.iter().zip(commits) {
                git.run(&["update-ref", name, commit]).await?;
            }
            let excluded: Vec<String> = known.iter().map(|id| format!("^{id}")).collect();
            let target = partial.to_string_lossy();
            let mut args = vec!["bundle", "create", &target];
            args.extend(names.iter().chain(&excluded).map(String::as_str));
            git.run(&args).await
        }
        .await;
        for name in &names {
            let _ = git.try_run(&["update-ref", "-d", name]).await;
        }
        bundled?;
        let again = snapshot(folder, &scratch.join("again"), &input.include).await?;
        if again.work == snap.work && again.index == snap.index && head(folder).await? == before {
            rename(&partial, &file)?;
            let branch = head_ref(folder).await?;
            let current = branch
                .as_deref()
                .filter(|_| folder.own)
                .and_then(|name| name.strip_prefix("refs/heads/"));
            let origin = match folder.own {
                true => {
                    git.try_run(&["config", "--get", "remote.origin.url"])
                        .await?
                }
                false => None,
            };
            let origin = origin
                .map(|url| url.trim().to_owned())
                .filter(|url| !url.is_empty());
            // A name given on arrival is not the person's: the work goes on under the one it had.
            let renamed = input.arrived.as_ref().and_then(Option::as_ref);
            let branch = match renamed {
                Some(renamed) if Some(renamed.to.as_str()) == current => renamed.from.clone(),
                _ => current.map(str::to_owned),
            };
            let code = MoveGit {
                branch,
                tip: tip.clone(),
                work,
                index,
                origin: origin.map(|url| without_credentials(&url)),
                prefix,
                submodules,
            };
            let left = MoveLeft {
                folder: input.folder.to_string_lossy().into_owned(),
                tip,
                tree: snap.work,
            };
            return Ok((code, left));
        }
        if attempt > 0 {
            break;
        }
    }
    Err(move_error(
        MoveErrorCode::Changed,
        "Files changed while they were being packed.",
    ))
}
