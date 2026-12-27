//! Replace across the project. The preview fixes the files and their hashes, so applying cannot
//! silently replace a newer version.

use std::path::PathBuf;

use fl_base::{BoxFuture, Error, Result, utf16};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::edit::save;
use crate::preview::preview_file;
use crate::search::{SearchOptions, literal_matches, search};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Command {
    action: Action,
    #[serde(flatten)]
    options: SearchOptions,
    replacement: String,
    #[serde(default)]
    files: Vec<Planned>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Preview,
    Apply,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Planned {
    path: String,
    expected_hash: String,
    count: usize,
}

fn replace(text: &str, command: &Command) -> (String, usize) {
    let found = literal_matches(text, &command.options);
    let mut output = String::with_capacity(text.len());
    let mut previous = 0;
    for range in &found {
        output.push_str(&text[previous..range.start]);
        output.push_str(&command.replacement);
        previous = range.end;
    }
    output.push_str(&text[previous..]);
    (output, found.len())
}

async fn preview(cwd: PathBuf, command: &Command) -> Result<Value> {
    let result = search(cwd.clone(), &command.options).await?;
    if result.limited {
        return Err(Error::invalid(
            "Refine your search before replacing: results are truncated.",
        ));
    }
    let mut paths: Vec<String> = result.matches.into_iter().map(|found| found.path).collect();
    // The matches of a file stand together.
    paths.dedup();
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    for path in paths {
        let file = preview_file(cwd.clone(), path.clone()).await?;
        let Some(expected_hash) = file.hash else {
            let reason = file.read_only_reason.unwrap_or("Read-only file.");
            skipped.push(json!({ "path": path, "reason": reason }));
            continue;
        };
        let (_, count) = replace(&file.text, command);
        if count > 0 {
            files.push(Planned {
                path,
                expected_hash,
                count,
            });
        }
    }
    Ok(json!({ "files": files, "skipped": skipped }))
}

async fn apply_one(cwd: PathBuf, planned: &Planned, command: &Command) -> Result<()> {
    let current = preview_file(cwd.clone(), planned.path.clone()).await?;
    if current.hash.as_ref() != Some(&planned.expected_hash) {
        return Err(Error::invalid(
            "File changed after preview. Run the search again.",
        ));
    }
    let (text, count) = replace(&current.text, command);
    if count != planned.count {
        return Err(Error::invalid("Match count changed. Run the search again."));
    }
    let (path, expected) = (planned.path.clone(), planned.expected_hash.clone());
    crate::on_disk(move || {
        if text.len() > crate::PREVIEW_BYTES {
            return Err(Error::invalid(crate::preview::TOO_LARGE));
        }
        save(&cwd, &path, &text, &expected).map(drop)
    })
    .await
}

fn check(command: &Command) -> Result<()> {
    command.options.check()?;
    if utf16::len(&command.replacement) > 10_000 {
        return Err(Error::invalid("The replacement is too long."));
    }
    if matches!(command.action, Action::Apply) {
        let valid = |file: &Planned| {
            !file.path.is_empty() && file.expected_hash.len() == 64 && file.count > 0
        };
        if command.files.is_empty() || command.files.len() > 500 || !command.files.iter().all(valid)
        {
            return Err(Error::invalid("Preview the replacement again."));
        }
    }
    Ok(())
}

/// Runs `{action: "preview" | "apply", query, replacement, ..}`.
pub fn replace_workspace(cwd: PathBuf, input: Value) -> BoxFuture<'static, Result<Value>> {
    Box::pin(async move {
        let command: Command = crate::command(input, "replacement")?;
        check(&command)?;
        if matches!(command.action, Action::Preview) {
            return preview(cwd, &command).await;
        }
        let mut completed = Vec::new();
        let mut errors = Vec::new();
        for planned in &command.files {
            match apply_one(cwd.clone(), planned, &command).await {
                Ok(()) => completed.push(&planned.path),
                Err(error) => {
                    errors.push(json!({ "path": planned.path, "message": error.message }));
                }
            }
        }
        Ok(json!({ "completed": completed, "errors": errors }))
    })
}
