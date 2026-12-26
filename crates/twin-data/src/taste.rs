//! Memory written as Markdown, including the Taste files of Command Code.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use fl_base::strings::trim;
use fl_base::{Abort, Result, utf16};
use fl_proto_services::twin::TwinSourceId;

use crate::files::{file_name, matching_files, regular_text};
use crate::sources::{SourceMessage, safe, session_key};

const MAX_ITEM_CHARS: usize = 16_000;

/// One memory item, unless it is empty, too long or carries a secret.
pub(crate) fn memory_message(
    source: TwinSourceId,
    session: &str,
    reference: String,
    text: &str,
    secrets: &[String],
) -> Option<SourceMessage> {
    let text = trim(text);
    if text.is_empty() || utf16::len(text) > MAX_ITEM_CHARS || safe(text, secrets) != text {
        return None;
    }
    Some(SourceMessage::new(
        source,
        session_key(session),
        reference,
        text.to_owned(),
        text,
    ))
}

struct Taste<'a> {
    path: &'a str,
    scope: &'a str,
    secrets: &'a [String],
    category: String,
    section: String,
    bullet: String,
    line: usize,
    found: Vec<SourceMessage>,
}

impl Taste<'_> {
    fn flush(&mut self) {
        let bullet = std::mem::take(&mut self.bullet);
        let clean = trim(&bullet);
        // A category redirect is no learning.
        if clean.is_empty() || clean.starts_with("See [") && clean.contains("taste.md)") {
            return;
        }
        let prefix: Vec<&str> = [self.scope, &self.category, &self.section]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        let body = if prefix.is_empty() {
            clean.to_owned()
        } else {
            format!("[Taste: {}]\n{clean}", prefix.join(" / "))
        };
        let category = if self.category.is_empty() {
            "root"
        } else {
            &self.category
        };
        self.found.extend(memory_message(
            TwinSourceId::Commandcode,
            &format!("taste:{}:{category}", self.scope),
            format!("{}:{}", self.path, self.line),
            &body,
            self.secrets,
        ));
    }
}

/// The `- ...` learnings of a `taste.md`, each with its category and section.
pub fn parse_taste_markdown(
    content: &str,
    path: &str,
    scope: &str,
    secrets: &[String],
) -> Vec<SourceMessage> {
    let mut taste = Taste {
        path,
        scope,
        secrets,
        category: String::new(),
        section: String::new(),
        bullet: String::new(),
        line: 1,
        found: Vec::new(),
    };
    for (index, raw) in content.split('\n').enumerate() {
        let line = trim(raw);
        if let Some(title) = line.strip_prefix("# ") {
            taste.flush();
            taste.category = trim(title).to_owned();
            taste.section.clear();
        } else if line.starts_with("## ") || line.starts_with("### ") {
            taste.flush();
            taste.section = trim(line.trim_start_matches('#')).to_owned();
        } else if let Some(bullet) = line.strip_prefix("- ") {
            taste.flush();
            taste.bullet = bullet.to_owned();
            taste.line = index + 1;
        } else if !taste.bullet.is_empty() {
            if line.is_empty() {
                taste.flush();
            } else {
                taste.bullet.push('\n');
                taste.bullet.push_str(line);
            }
        }
    }
    taste.flush();
    taste.found
}

/// The Taste folders of the user, of this project and of every project in the home folder.
fn taste_dirs(cwd: &Path, home: &Path, abort: &Abort) -> Result<Vec<(PathBuf, String)>> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut add = |directory: PathBuf, scope: String| {
        if !seen.contains(&directory)
            && fs::symlink_metadata(&directory).is_ok_and(|info| info.is_dir())
        {
            seen.insert(directory.clone());
            found.push((directory, scope));
        }
    };
    add(home.join(".commandcode/taste"), "global".to_owned());
    add(
        cwd.join(".commandcode/taste"),
        format!("project:{}", file_name(cwd)),
    );
    let mut projects: Vec<_> = fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect();
    projects.sort();
    for name in projects {
        abort.check()?;
        add(
            home.join(&name).join(".commandcode/taste"),
            format!("project:{name}"),
        );
    }
    Ok(found)
}

/// The learnings of every Taste file, and how many files had text.
pub fn collect_command_code_taste(
    cwd: &Path,
    home: &Path,
    secrets: &[String],
    abort: &Abort,
) -> Result<(Vec<SourceMessage>, usize)> {
    let mut messages = Vec::new();
    let mut count = 0;
    for (directory, scope) in taste_dirs(cwd, home, abort)? {
        let is_taste = |path: &Path| file_name(path) == "taste.md";
        for file in matching_files(&directory, abort, &is_taste, 3)? {
            let Some(text) = regular_text(&file).filter(|text| !trim(text).is_empty()) else {
                continue;
            };
            count += 1;
            let category = file
                .parent()
                .and_then(|parent| parent.strip_prefix(&directory).ok())
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default();
            let label = if category.is_empty() {
                scope.clone()
            } else {
                format!("{scope}/{category}")
            };
            messages.extend(parse_taste_markdown(
                &text,
                &file.to_string_lossy(),
                &label,
                secrets,
            ));
        }
    }
    Ok((messages, count))
}

/// A Markdown memory file as one item per heading, or per paragraph when a section is too long.
pub(crate) fn split_markdown(
    content: &str,
    source: TwinSourceId,
    path: &str,
    label: &str,
    secrets: &[String],
) -> Vec<SourceMessage> {
    let mut found = Vec::new();
    let mut section = String::new();
    let mut buffer: Vec<&str> = Vec::new();
    let mut start = 1;
    let mut flush = |section: &str, buffer: &mut Vec<&str>, start: usize| {
        let body = buffer.join("\n");
        buffer.clear();
        let body = trim(&body);
        if body.is_empty() {
            return;
        }
        let head = if section.is_empty() {
            format!("[Memory: {label}]\n")
        } else {
            format!("[Memory: {label} / {section}]\n")
        };
        let mut add = |text: &str| {
            found.extend(memory_message(
                source,
                &format!("memory:{path}"),
                format!("{path}:{start}"),
                text,
                secrets,
            ));
        };
        let whole = format!("{head}{body}");
        if utf16::len(&whole) <= MAX_ITEM_CHARS {
            return add(&whole);
        }
        for chunk in body.split("\n\n").map(trim).filter(|c| !c.is_empty()) {
            add(utf16::head(&format!("{head}{chunk}"), MAX_ITEM_CHARS));
        }
    };
    for (index, raw) in content.split('\n').enumerate() {
        let line = trim(raw);
        if line.starts_with('#') {
            flush(&section, &mut buffer, start);
            section = line
                .split_once(' ')
                .map_or(line, |(_, title)| trim(title))
                .to_owned();
            start = index + 1;
        } else {
            if buffer.is_empty() {
                start = index + 1;
            }
            buffer.push(raw);
        }
    }
    flush(&section, &mut buffer, start);
    found
}
