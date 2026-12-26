//! The `.gitignore` files of the workspace, for listings that do not walk the tree.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder};

const MAX_IGNORE_BYTES: u64 = 1024 * 1024;

pub(crate) struct Ignores {
    root: PathBuf,
    files: HashMap<String, Option<Gitignore>>,
}

impl Ignores {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            files: HashMap::new(),
        }
    }

    fn load(root: &Path, directory: &str) -> Option<Gitignore> {
        let folder = root.join(directory);
        let file = folder.join(".gitignore");
        let info = std::fs::symlink_metadata(&file).ok()?;
        if !info.is_file() || info.len() > MAX_IGNORE_BYTES {
            return None;
        }
        let mut builder = GitignoreBuilder::new(&folder);
        for line in std::fs::read_to_string(&file).ok()?.lines() {
            // A rule that cannot be parsed is skipped, as the others still hold.
            let _ = builder.add_line(None, line);
        }
        builder.build().ok()
    }

    /// Whether the entry itself is ignored. `relative` is its path below the root; the folders above
    /// it are not judged, so that a listing of an ignored folder still shows its content.
    pub fn ignored(&mut self, relative: &str, is_directory: bool) -> bool {
        // A path outside the root has no rules.
        if Path::new(relative).is_absolute() {
            return false;
        }
        let path = self.root.join(relative);
        let mut ignored = false;
        let folders =
            std::iter::once("").chain(relative.match_indices('/').map(|(at, _)| &relative[..at]));
        for folder in folders {
            let root = &self.root;
            let rules = self
                .files
                .entry(folder.to_owned())
                .or_insert_with(|| Self::load(root, folder));
            if let Some(rules) = rules {
                let matched = rules.matched(&path, is_directory);
                if !matched.is_none() {
                    ignored = matched.is_ignore();
                }
            }
        }
        ignored
    }
}
