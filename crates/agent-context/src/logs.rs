//! Full texts that are kept on disk when the model gets only an excerpt.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::hash::stable_id;
use fl_base::redact::Redactor;
use fl_base::{Error, Result, task};

const MAX_NAME: usize = 120;
const POINTER: &str = "[full output: ";

/// A text for the log folder of the session.
pub(crate) struct LogFile {
    path: PathBuf,
    text: String,
}

impl LogFile {
    /// `id` names the file, as the id of a tool call does. A provider may repeat an id, so the name
    /// also carries a fingerprint of the text.
    pub fn new(folder: &Path, id: &str, text: &str) -> Self {
        let plain = |char: char| char.is_ascii_alphanumeric() || matches!(char, '_' | '-');
        let mut name: String = id
            .chars()
            .take(MAX_NAME)
            .map(|char| if plain(char) { char } else { '_' })
            .collect();
        if name.is_empty() {
            name.push_str("call");
        }
        Self {
            path: folder.join(format!("{name}-{}.log", stable_id(text, 8))),
            text: text.to_owned(),
        }
    }

    /// The line that tells the model where the full text is.
    pub fn pointer(&self) -> String {
        format!("{POINTER}{}]", self.path.display())
    }
}

/// The pointer to a full output that a text already carries: a line of its own with an absolute
/// path. A text that merely quotes one is still saved.
pub(crate) fn known_pointer(text: &str) -> Option<&str> {
    text.rmatch_indices(POINTER).find_map(|(start, _)| {
        let (path, _) = text[start + POINTER.len()..].split_once(']')?;
        let end = start + POINTER.len() + path.len() + 1;
        let own_line = start == 0 || text[..start].ends_with('\n');
        (own_line && Path::new(path).is_absolute()).then_some(&text[start..end])
    })
}

/// Writes the files without secrets. The history may change only after it succeeded.
pub(crate) async fn write_logs(files: Vec<LogFile>, secrets: &Arc<Vec<String>>) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let secrets = secrets.clone();
    let write = move || {
        let redactor = Redactor::new(&secrets);
        for LogFile { path, text } in &files {
            path.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(path, redactor.text(text).as_bytes()))
                .map_err(|error| Error::file("write", path, error))?;
        }
        Ok(())
    };
    task::blocking("tool logs", Box::new(write)).await
}
