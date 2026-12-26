//! The text of a patch as file sections.

use std::collections::HashMap;

use crate::js::{head, trim};

const BEGIN: &str = "*** Begin Patch";
const END: &str = "*** End Patch";
const ADD_FILE: &str = "*** Add File: ";
const UPDATE_FILE: &str = "*** Update File: ";
const DELETE_FILE: &str = "*** Delete File: ";
const MOVE_TO: &str = "*** Move to: ";
const END_OF_FILE: &str = "*** End of File";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkLineKind {
    Context,
    Add,
    Delete,
}

/// A line of a hunk without its leading mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HunkLine {
    pub kind: HunkLineKind,
    pub text: String,
}

/// One `@@` block.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hunk {
    /// A line of the file after which the hunk is looked for.
    pub anchor: Option<String>,
    /// The hunk is at the end of the file.
    pub eof: bool,
    pub lines: Vec<HunkLine>,
}

/// What a file section does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchOp {
    Add {
        content: Vec<String>,
    },
    Update {
        move_to: Option<String>,
        hunks: Vec<Hunk>,
    },
    Delete,
}

/// A file section and the line of the patch it starts at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchFile {
    pub path: String,
    pub op: PatchOp,
    pub line: usize,
}

fn header_path(line: &str, prefix: &str, number: usize) -> Result<String, String> {
    let path = trim(&line[prefix.len()..]);
    if path.is_empty() {
        return Err(format!("Line {number}: {} needs a path", prefix.trim_end()));
    }
    Ok(path.to_owned())
}

/// The context after `@@`, also after a unified range as in `@@ -a,b +c,d @@ context`.
fn anchor(line: &str) -> Option<String> {
    let mut rest = trim(&line[2..]);
    if rest.starts_with('-')
        && let Some(closing) = rest.find("@@")
    {
        rest = trim(&rest[closing + 2..]);
    }
    (!rest.is_empty()).then(|| rest.to_owned())
}

fn claim(claimed: &mut HashMap<String, usize>, path: &str, line: usize) -> Result<(), String> {
    match claimed.insert(path.to_owned(), line) {
        Some(previous) => Err(format!(
            "Line {line}: {path} is already changed by the file section at line {previous}"
        )),
        None => Ok(()),
    }
}

fn validate(files: &mut [PatchFile]) -> Result<(), String> {
    if files.is_empty() {
        return Err("Patch has no files".into());
    }
    let mut claimed = HashMap::new();
    for file in files {
        let line = file.line;
        claim(&mut claimed, &file.path, line)?;
        let PatchOp::Update { move_to, hunks } = &mut file.op else {
            continue;
        };
        if hunks.len() > 1 {
            hunks.retain(|hunk| !hunk.lines.is_empty() || hunk.anchor.is_some() || hunk.eof);
        }
        if hunks.is_empty() && move_to.is_none() {
            return Err(format!(
                "Line {line}: Update File needs at least one @@ hunk or a *** Move to line"
            ));
        }
        for (index, hunk) in hunks.iter().enumerate() {
            if hunk.lines.is_empty() && hunk.anchor.is_none() {
                return Err(format!("Line {line}: hunk {} is empty", index + 1));
            }
        }
        let changes = hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .any(|line| line.kind != HunkLineKind::Context);
        if !changes && move_to.is_none() {
            return Err(format!(
                "Line {line}: Update File has no changed lines; at least one hunk needs + or - lines"
            ));
        }
        if let Some(target) = move_to {
            if *target == file.path {
                return Err(format!(
                    "Line {line}: Move to must point at a different path"
                ));
            }
            claim(&mut claimed, target, line)?;
        }
    }
    Ok(())
}

/// One line that belongs to the section `op`.
fn content(op: &mut PatchOp, line: &str, number: usize) -> Result<(), String> {
    match op {
        PatchOp::Add { content } => {
            let text = line
                .strip_prefix('+')
                .ok_or_else(|| format!("Line {number}: Add File content must start with +"))?;
            content.push(text.to_owned());
        }
        PatchOp::Delete => {
            return Err(format!("Line {number}: Delete File does not take content"));
        }
        PatchOp::Update { hunks, .. } => {
            let Some(hunk) = hunks.last_mut() else {
                if line.is_empty() {
                    return Ok(());
                }
                return Err(format!("Line {number}: expected @@ before update content"));
            };
            let (kind, text) = match line.as_bytes().first() {
                None => (HunkLineKind::Context, ""),
                Some(b'+') => (HunkLineKind::Add, &line[1..]),
                Some(b'-') => (HunkLineKind::Delete, &line[1..]),
                Some(b' ') => (HunkLineKind::Context, &line[1..]),
                // `\ No newline at end of file`
                Some(b'\\') => return Ok(()),
                Some(_) => {
                    return Err(format!(
                        "Line {number}: hunk line must start with a space, + or -"
                    ));
                }
            };
            hunk.lines.push(HunkLine {
                kind,
                text: text.to_owned(),
            });
        }
    }
    Ok(())
}

/// Reads the whole patch; the error names the line that is wrong.
pub fn parse_apply_patch(patch: &str) -> Result<Vec<PatchFile>, String> {
    let source = patch
        .strip_prefix('\u{feff}')
        .unwrap_or(patch)
        .replace("\r\n", "\n");
    let mut lines = source
        .split('\n')
        .enumerate()
        .map(|(index, line)| (index + 1, line))
        .skip_while(|(_, line)| line.is_empty());
    if lines.next().is_none_or(|(_, line)| line != BEGIN) {
        return Err(format!("Patch must start with {BEGIN}"));
    }
    let mut files: Vec<PatchFile> = Vec::new();
    let mut ended = false;
    for (number, line) in lines.by_ref() {
        if line == END {
            ended = true;
            break;
        }
        let header = if line.starts_with(ADD_FILE) {
            Some((
                ADD_FILE,
                PatchOp::Add {
                    content: Vec::new(),
                },
            ))
        } else if line.starts_with(UPDATE_FILE) {
            Some((
                UPDATE_FILE,
                PatchOp::Update {
                    move_to: None,
                    hunks: Vec::new(),
                },
            ))
        } else if line.starts_with(DELETE_FILE) {
            Some((DELETE_FILE, PatchOp::Delete))
        } else {
            None
        };
        if let Some((prefix, op)) = header {
            files.push(PatchFile {
                path: header_path(line, prefix, number)?,
                op,
                line: number,
            });
            continue;
        }
        let current = files.last_mut();
        if line.starts_with(MOVE_TO) {
            let Some(PatchFile {
                path,
                op: PatchOp::Update { move_to, .. },
                ..
            }) = current
            else {
                return Err(format!(
                    "Line {number}: *** Move to: is only valid inside Update File"
                ));
            };
            if move_to.is_some() {
                return Err(format!("Line {number}: Move to is already set for {path}"));
            }
            *move_to = Some(header_path(line, MOVE_TO, number)?);
        } else if line == END_OF_FILE {
            let hunk = match current.map(|file| &mut file.op) {
                Some(PatchOp::Update { hunks, .. }) => hunks.last_mut(),
                _ => None,
            };
            hunk.ok_or_else(|| {
                format!("Line {number}: {END_OF_FILE} is only valid inside an update hunk")
            })?
            .eof = true;
        } else if line.starts_with("@@") {
            let Some(PatchOp::Update { hunks, .. }) = current.map(|file| &mut file.op) else {
                return Err(format!(
                    "Line {number}: @@ is only valid inside Update File"
                ));
            };
            hunks.push(Hunk {
                anchor: anchor(line),
                ..Hunk::default()
            });
        } else if line.starts_with("*** ") {
            return Err(format!(
                "Line {number}: unknown patch header {}",
                head(line, 40)
            ));
        } else {
            let file = current.ok_or_else(|| format!("Line {number}: expected a file header"))?;
            content(&mut file.op, line, number)?;
        }
    }
    if !ended {
        return Err(format!("Patch must end with {END}"));
    }
    if let Some((number, _)) = lines.find(|(_, line)| !trim(line).is_empty()) {
        return Err(format!("Line {number}: unexpected text after {END}"));
    }
    validate(&mut files)?;
    Ok(files)
}
