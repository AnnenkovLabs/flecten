//! What the agent wrote in a sandbox that git does not see.

use std::collections::BTreeSet;
use std::path::Path;

use fl_base::{BoxFuture, Result};
use fl_checkpoints::CheckpointStore;
use fl_ports::Checkpoints;

use super::git::{GitOptions, failed, git, nul_fields, tail};

/// The tools that write a file themselves. What a command made is not the agent's writing.
const FILE_TOOLS: [&str; 4] = ["write", "edit", "apply_patch", "notebook_edit"];

/// The files of the file tools, as the checkpoints of the sandbox recorded them, that are still
/// there and that git ignores: they are in no commit and in no patch.
pub(super) fn written_ignored(folder: &Path) -> BoxFuture<'_, Result<Vec<String>>> {
    Box::pin(async move {
        let made = CheckpointStore::new(folder, None).list().await?;
        let written: BTreeSet<String> = made
            .into_iter()
            .filter(|checkpoint| FILE_TOOLS.contains(&checkpoint.tool.as_str()))
            .flat_map(|checkpoint| checkpoint.files)
            .map(|file| file.path)
            // The folder for what may be thrown away.
            .filter(|path| !path.starts_with(".flecten-scratch/"))
            .filter(|path| folder.join(path).is_file())
            .collect();
        if written.is_empty() {
            return Ok(Vec::new());
        }
        let input: String = written.iter().flat_map(|path| [path, "\0"]).collect();
        let options = GitOptions {
            input: Some(input.into_bytes()),
            ..GitOptions::default()
        };
        let found = git(folder, &["check-ignore", "-z", "--stdin"], options).await;
        // Exit code 1 only says that none of them is ignored.
        if !found.ok && found.code != 1 {
            return Err(failed(format!("git check-ignore: {}", tail(&found.stderr))));
        }
        let found = found.text();
        Ok(nul_fields(&found).into_iter().map(str::to_owned).collect())
    })
}
