//! The session folders of a chat as a git bundle, so git checks every byte on arrival.

use std::collections::BTreeSet;
use std::fs;
use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};

use fl_base::fs::{create_dir_durable, write_atomic_sync};
use fl_base::paths::{canonical_path, project_paths, session_paths};
use fl_base::{Abort, Error, Result, json};
use fl_events::{Event, EventKind};
use fl_store::events::{MARK_FILE, is_valid_session_id, read_tolerant};
use serde::Deserialize;
use serde_json::{Value, json as value};

use crate::error::failed;
use crate::folder_state::{create, write};
use crate::git::{Git, RAW_ATTRIBUTES};

const REF: &str = "refs/flecten/chat";
const ORIGIN: &str = "origin.json";

#[derive(Deserialize)]
struct Origin {
    cwd: String,
}

/// A store with no user configuration and no conversion: the chat travels byte for byte.
async fn chat_repo(scratch: &Path, work_tree: &Path, abort: &Abort) -> Result<Git> {
    let repo = scratch.join("chat");
    let _ = fs::remove_dir_all(&repo);
    create(&repo)?;
    let quiet = |git: Git| {
        git.with_env("GIT_CONFIG_NOSYSTEM", "1")
            .with_env("GIT_CONFIG_GLOBAL", "/dev/null")
    };
    quiet(Git::new(&repo, abort))
        .run(&["init", "--quiet"])
        .await?;
    let git_dir = repo.join(".git");
    create(&git_dir.join("info"))?;
    write(&git_dir.join("info").join("attributes"), RAW_ATTRIBUTES)?;
    Ok(quiet(Git::new(work_tree, abort))
        .with_env("GIT_DIR", git_dir)
        .with_env("GIT_WORK_TREE", work_tree))
}

fn children(event: &Event, ids: &mut BTreeSet<String>) {
    let (EventKind::WorkerEvent { event } | EventKind::SubagentEvent { event, .. }) = &event.kind
    else {
        return;
    };
    if let Some(child) = event.session().filter(|id| is_valid_session_id(id)) {
        ids.insert(child.to_owned());
    }
    children(event, ids);
}

/// The session, its Worker and the child sessions whose logs its journals point at.
async fn session_folders(cwd: &Path, session_id: &str) -> Result<BTreeSet<String>> {
    let own = [session_id.to_owned(), format!("{session_id}_worker")];
    let mut ids = BTreeSet::from(own.clone());
    for id in own {
        for envelope in read_tolerant(&session_paths(cwd, &id)?.events)
            .await?
            .envelopes
        {
            children(&envelope.event, &mut ids);
        }
    }
    Ok(ids)
}

/// Writes the chat of `session_id` to the bundle `file`.
pub async fn pack_chat_bundle(
    cwd: &Path,
    session_id: &str,
    file: &Path,
    scratch: &Path,
    abort: &Abort,
) -> Result<()> {
    let state = project_paths(cwd).flecten;
    let git = chat_repo(scratch, &state, abort).await?;
    let mut folders = Vec::new();
    for id in session_folders(cwd, session_id).await? {
        if session_paths(cwd, &id)?.events.exists() {
            folders.push(format!("sessions/{id}"));
        }
    }
    let excluded: Vec<String> = folders
        .iter()
        .map(|folder| format!(":(exclude){folder}/{MARK_FILE}"))
        .collect();
    let mut add = vec!["add", "-f", "--"];
    add.extend(folders.iter().chain(&excluded).map(String::as_str));
    git.run(&add).await?;
    let cwd = canonical_path(cwd)?;
    let origin = serde_json::to_string(&value!({ "cwd": cwd.to_string_lossy() }))?;
    let args = ["hash-object", "-w", "--stdin"];
    let origin = git.feed(&args, Some(origin.into_bytes())).await?;
    let entry = format!("100644,{},{ORIGIN}", origin.trim());
    git.run(&["update-index", "--add", "--cacheinfo", &entry])
        .await?;
    let tree = git.line(&["write-tree"]).await?;
    let commit = git
        .line(&["commit-tree", &tree, "-m", "flecten: chat"])
        .await?;
    git.run(&["update-ref", REF, &commit]).await?;
    git.run(&["bundle", "create", &file.to_string_lossy(), REF])
        .await?;
    Ok(())
}

/// The session a listed entry belongs to; `Err` for an entry a chat bundle may not hold.
fn entry_session(entry: &str) -> Result<Option<String>> {
    let (info, path) = entry.split_once('\t').unwrap_or_default();
    let mut parts = path.split('/');
    let plain = info.starts_with("100644 ") || info.starts_with("100755 ");
    let id = match (parts.next(), parts.next(), parts.next()) {
        (Some("sessions"), Some(id), Some(_)) if is_valid_session_id(id) => Some(id.to_owned()),
        _ => None,
    };
    let climbs = path.split('/').any(|part| part == ".." || part == ".git");
    if !plain || (path != ORIGIN && id.is_none()) || climbs {
        return Err(failed(format!("The chat package holds {path}.")));
    }
    Ok(id)
}

/// Writes the chat of a bundle into `staging/sessions`, with its paths moved to this computer.
/// Answers the session folders it holds.
pub async fn unpack_chat_bundle(
    file: &Path,
    staging: &Path,
    scratch: &Path,
    cwd: &Path,
    session_id: &str,
    abort: &Abort,
) -> Result<BTreeSet<String>> {
    let _ = fs::remove_dir_all(staging);
    create_dir_durable(staging, Some(0o700))?;
    let git = chat_repo(scratch, staging, abort).await?;
    let refs = format!("{REF}:{REF}");
    git.run(&[
        "fetch",
        "--quiet",
        "--no-tags",
        &file.to_string_lossy(),
        &refs,
    ])
    .await?;
    let mut folders = BTreeSet::new();
    for entry in git
        .list(&["ls-tree", "-r", "-z", "--full-tree", REF])
        .await?
    {
        folders.extend(entry_session(&entry)?);
    }
    if !folders.contains(session_id) {
        return Err(failed("The chat package does not hold this chat."));
    }
    git.run(&["read-tree", REF]).await?;
    let prefix = format!("--prefix={}/", staging.display());
    git.run(&["checkout-index", "-a", "-f", &prefix]).await?;
    let origin = staging.join(ORIGIN);
    let text = fs::read_to_string(&origin).map_err(|error| Error::file("read", &origin, error))?;
    let origin: Origin = json::parse_as(&text)?;
    if origin.cwd.is_empty() {
        return Err(failed("The package is damaged: it names no folder."));
    }
    let moved = moved_paths(&origin.cwd, cwd, session_id)?;
    for id in [session_id.to_owned(), format!("{session_id}_worker")] {
        if folders.contains(&id) {
            relocate(&staging.join("sessions").join(&id), &moved)?;
        }
    }
    let events = staging
        .join("sessions")
        .join(session_id)
        .join("events.jsonl");
    if read_tolerant(&events).await?.envelopes.is_empty() {
        return Err(failed("The chat package has no readable history."));
    }
    Ok(folders)
}

/// The page and log folders of the chat and its Worker there, each with where it is here. The other
/// computer may use the other separator, so its paths are joined as text.
fn moved_paths(from: &str, to: &Path, id: &str) -> Result<Vec<(String, String)>> {
    let windows = !from.starts_with('/') && from.contains('\\');
    let separator = if windows { "\\" } else { "/" };
    let root = from.trim_end_matches(['/', '\\']);
    let mut pairs = Vec::new();
    for id in [id.to_owned(), format!("{id}_worker")] {
        let here: PathBuf = session_paths(to, &id)?.session;
        for folder in ["pages", "logs"] {
            let source = [root, ".flecten", "sessions", &id, folder].join(separator);
            let target = here.join(folder).to_string_lossy().into_owned();
            // With the separator behind the folder first, so that it changes too.
            pairs.push((
                format!("{source}{separator}"),
                format!("{target}{MAIN_SEPARATOR_STR}"),
            ));
            pairs.push((source, target));
        }
    }
    Ok(pairs)
}

fn repoint(event: &mut Value, moved: &[(String, String)]) -> bool {
    if event["type"] == "worker.event" {
        return event
            .get_mut("event")
            .is_some_and(|inner| repoint(inner, moved));
    }
    if event["type"] != "context.compacted" {
        return false;
    }
    let mut changed = false;
    for key in ["summary", "path"] {
        if let Some(Value::String(text)) = event.get_mut(key) {
            for (source, target) in moved {
                if text.contains(source.as_str()) {
                    *text = text.replace(source.as_str(), target);
                    changed = true;
                }
            }
        }
    }
    changed
}

/// Compaction summaries name pages and logs by their absolute paths on the other computer.
fn relocate(folder: &Path, moved: &[(String, String)]) -> Result<()> {
    let file = folder.join("events.jsonl");
    let Ok(text) = fs::read_to_string(&file) else {
        return Ok(());
    };
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            // A line the other computer could not read stays as it was.
            let Ok(mut envelope) = json::parse(line) else {
                return line.to_owned();
            };
            let changed = envelope
                .get_mut("event")
                .is_some_and(|event| repoint(event, moved));
            match changed {
                true => json::stringify(&envelope),
                false => line.to_owned(),
            }
        })
        .collect();
    write_atomic_sync(&file, lines.join("\n").as_bytes(), Some(0o600))
}

pub(crate) async fn verify_bundle(git: &Git, file: &Path) -> Result<()> {
    let file = file.to_string_lossy();
    let out = git.output(&["bundle", "verify", &file], None).await?;
    if !crate::git::succeeded(&out) {
        return Err(failed(format!("The package is damaged: {}", out.stderr)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{moved_paths, repoint};

    #[test]
    fn paths_of_a_windows_computer_are_moved_here() {
        let here = fl_base::testing::temp_dir();
        let moved = moved_paths(r"C:\p", &here, "s").unwrap();
        let mut event = json!({
            "type": "context.compacted",
            "summary": r"see C:\p\.flecten\sessions\s\pages\1.md",
        });
        assert!(repoint(&mut event, &moved));
        let page = fl_base::paths::resolve(&here.join(".flecten/sessions/s/pages/1.md"));
        assert_eq!(event["summary"], format!("see {}", page.display()));
    }

    #[test]
    fn a_chat_bundle_holds_only_session_files() {
        let entry = |path: &str| super::entry_session(&format!("100644 blob x\t{path}"));
        assert_eq!(
            entry("sessions/s/events.jsonl").unwrap().as_deref(),
            Some("s")
        );
        assert_eq!(entry("origin.json").unwrap(), None);
        assert!(entry("sessions/s/../../x").is_err());
        assert!(entry("config.json").is_err());
        assert!(super::entry_session("120000 blob x\tsessions/s/link").is_err());
    }
}
