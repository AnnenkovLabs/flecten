//! Keeps passwords that went into a page out of the files a browser call writes.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::time::epoch_ms;
use fl_base::{BoxFuture, Error, Result, task, utf16};
use regex::bytes::{NoExpand, Regex, RegexBuilder};

use crate::private::encodings;

const HIDDEN: &[u8] = b"[saved password]";
/// A shorter value would blank ordinary words.
const SHORTEST: usize = 3;
/// How much older than the call a file may look: some disks keep only whole seconds.
const SLACK_MS: i64 = 1_000;

/// What a call may have written.
pub struct Written {
    /// The file it was asked to write.
    pub file: Option<PathBuf>,
    /// The browser folder of the chat.
    pub folder: PathBuf,
    /// When the call began, in epoch milliseconds.
    pub since: i64,
}

/// The ways the passwords show up, longest first.
pub fn password_forms(passwords: &HashSet<String>) -> Vec<String> {
    let long = passwords
        .iter()
        .filter(|password| utf16::len(password) >= SHORTEST);
    let forms: HashSet<String> = long.flat_map(|password| encodings(password)).collect();
    let mut forms: Vec<String> = forms.into_iter().collect();
    forms.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    forms
}

/// Byte by byte, so that a saved binary body survives.
fn mask_file(path: &Path, forms: &Regex) -> Result<()> {
    let bytes = match std::fs::read(path) {
        // A file that was refused was not written.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        bytes => bytes.map_err(|error| Error::file("read", path, error))?,
    };
    if forms.is_match(&bytes) {
        let masked = forms.replace_all(&bytes, NoExpand(HIDDEN));
        std::fs::write(path, masked).map_err(|error| Error::file("write", path, error))?;
    }
    Ok(())
}

/// The files below a folder that were written since then.
fn fresh(folder: &Path, since: i64, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            fresh(&path, since, found);
            continue;
        }
        let Ok(info) = std::fs::metadata(&path) else {
            continue;
        };
        if info.is_file()
            && info
                .modified()
                .is_ok_and(|at| epoch_ms(at) >= since - SLACK_MS)
        {
            found.push(path);
        }
    }
}

/// Cleans a saved file and whatever the call wrote into the browser folder of the chat.
pub fn mask_written(forms: Vec<String>, written: Written) -> BoxFuture<'static, Result<()>> {
    if forms.is_empty() {
        return Box::pin(std::future::ready(Ok(())));
    }
    task::blocking(
        "hide passwords in files",
        Box::new(move || {
            let forms: Vec<String> = forms.iter().map(|form| regex::escape(form)).collect();
            // Many long passwords must not pass a limit and leave the file as it is.
            let forms = RegexBuilder::new(&forms.join("|"))
                .unicode(false)
                .size_limit(usize::MAX)
                .build();
            let forms = forms.map_err(|error| Error::internal(error.to_string()))?;
            let mut files = Vec::new();
            fresh(&written.folder, written.since, &mut files);
            files.extend(written.file);
            files.iter().try_for_each(|file| mask_file(file, &forms))
        }),
    )
}
