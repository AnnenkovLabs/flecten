//! A merge tried in a scratch repository, and what its conflicts are.

use fl_base::Result;
use indexmap::IndexMap;

use crate::git::{Scratch, failure};

pub(crate) struct Trial {
    pub tree: String,
    pub files: Vec<String>,
    /// Files whose conflict markers cannot express, each with the reason in plain words.
    pub unsettled: Vec<String>,
    pub clean: bool,
}

/// Why markers cannot show the conflict of a path with these stages in the index, when they cannot.
fn markerless(stages: &IndexMap<String, String>) -> Option<&'static str> {
    let [base, mine, theirs] = ["1", "2", "3"].map(|stage| stages.get(stage).map(String::as_str));
    let regular = matches!(mine, Some("100644" | "100755"));
    if base.is_some() && !(mine.is_some() && theirs.is_some()) {
        Some("deleted on one side and changed on the other")
    } else if base.is_none() {
        Some("added on both sides with different content")
    } else if !regular || mine != theirs || mine != base {
        Some("changed in a way a text merge cannot show, such as a mode, link, submodule or rename")
    } else {
        None
    }
}

/// Merges two commits of the scratch repository. A conflicting file keeps its markers inside the
/// resulting tree. Every merge here names the head `remote` and the base `base`, so markers read
/// alike.
pub(crate) async fn trial(
    scratch: &Scratch,
    ours: &str,
    theirs: &str,
    merge_base: Option<&str>,
) -> Result<Trial> {
    let base = merge_base.map(|base| format!("--merge-base={base}"));
    let mut args = vec!["merge-tree", "--write-tree", "-z", "--no-messages"];
    args.extend(base.as_deref());
    args.extend([ours, theirs]);
    let out = scratch.run(&args).await?;
    let mut entries = out.stdout.split('\0').filter(|entry| !entry.is_empty());
    let tree = entries.next().unwrap_or_default().to_owned();
    // Exit 1 is a merge with conflicts; anything without a tree on the first line is a real failure.
    if tree.len() < 40 || tree.contains(' ') {
        return Err(failure("Could not merge the branches", &out));
    }
    let mut stages: IndexMap<&str, IndexMap<String, String>> = IndexMap::new();
    for entry in entries {
        let (info, path) = entry.split_once('\t').unwrap_or((entry, ""));
        let mut parts = info.split(' ');
        let mode = parts.next().unwrap_or_default();
        let stage = parts.nth(1).unwrap_or_default();
        stages
            .entry(path)
            .or_default()
            .insert(stage.to_owned(), mode.to_owned());
    }
    let (mut files, mut unsettled) = (Vec::new(), Vec::new());
    for (path, found) in stages {
        let mut why = markerless(&found);
        if why.is_none() {
            let blob = format!("{tree}:{path}");
            let text = scratch.run(&["cat-file", "-p", &blob]).await?.stdout;
            if !text.split('\n').any(|line| line.starts_with("<<<<<<< ")) {
                why = Some("binary, so it has no markers");
            }
        }
        match why {
            Some(why) => unsettled.push(format!("{path}: {why}")),
            None => files.push(path.to_owned()),
        }
    }
    Ok(Trial {
        tree,
        files,
        unsettled,
        clean: out.ok,
    })
}

pub(crate) fn marker_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .filter(|line| line.starts_with("<<<<<<< ") || line.starts_with(">>>>>>> "))
}
