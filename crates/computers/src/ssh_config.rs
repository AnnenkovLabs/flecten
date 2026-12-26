//! Host names of the person's own SSH configuration.

use std::path::{Path, PathBuf};

use fl_base::BoxFuture;
use fl_base::paths::{home_dir, resolve_from};
use globset::GlobBuilder;

const DEPTH: u8 = 5;
const LIMIT: usize = 200;

/// Names a person may type after `ssh`, from the `Host` lines of their configuration.
pub fn ssh_hosts(path: Option<PathBuf>) -> BoxFuture<'static, Vec<String>> {
    Box::pin(async move {
        let path = path.unwrap_or_else(|| home_dir().join(".ssh").join("config"));
        fl_base::task::blocking(
            "ssh config",
            Box::new(move || {
                let base = path.parent().map(Path::to_owned).unwrap_or_default();
                let mut names = Vec::new();
                read(&path, &base, 0, &mut names);
                names.truncate(LIMIT);
                Ok(names)
            }),
        )
        .await
        .unwrap_or_default()
    })
}

fn read(path: &Path, base: &Path, depth: u8, names: &mut Vec<String>) {
    // These are only suggestions: a file that cannot be read adds none.
    let Ok(text) = fl_base::fs::read_text(path, 1024 * 1024) else {
        return;
    };
    for line in text.split('\n') {
        // ponytail: a quoted path with spaces is split; parse the quotes if someone needs one.
        let line = line.replace('\t', " ").replacen('=', " ", 1);
        let mut words = line
            .split(' ')
            .map(|word| word.replace('"', "").trim().to_owned())
            .filter(|word| !word.is_empty());
        let Some(keyword) = words.next() else {
            continue;
        };
        let values = words.take_while(|word| !word.starts_with('#'));
        match keyword.to_lowercase().as_str() {
            "host" => {
                for name in values {
                    if !name.contains(['*', '?', '!']) && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            "include" if depth < DEPTH => {
                for value in values {
                    for file in included(&value, base) {
                        read(&file, base, depth + 1, names);
                    }
                }
            }
            _ => {}
        }
    }
}

fn included(value: &str, base: &Path) -> Vec<PathBuf> {
    let value = match value.strip_prefix("~/") {
        Some(rest) => home_dir().join(rest),
        None => PathBuf::from(value),
    };
    let path = resolve_from(base, &value);
    let wild = |text: &std::ffi::OsStr| text.to_string_lossy().contains(['*', '?', '[']);
    if !wild(path.as_os_str()) {
        return vec![path];
    }
    // The fixed start of the pattern is listed; each wild part matches one level.
    let mut found = vec![PathBuf::new()];
    for part in path.components() {
        let part = part.as_os_str();
        if !wild(part) {
            found.iter_mut().for_each(|at| at.push(part));
            continue;
        }
        let pattern = part.to_string_lossy();
        let Ok(glob) = GlobBuilder::new(&pattern).literal_separator(true).build() else {
            return Vec::new();
        };
        let glob = glob.compile_matcher();
        let mut next = Vec::new();
        for directory in &found {
            for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
                let name = entry.file_name();
                let hidden = name.to_string_lossy().starts_with('.') && !pattern.starts_with('.');
                if !hidden && glob.is_match(&name) {
                    next.push(entry.path());
                }
            }
        }
        found = next;
    }
    found.retain(|path| path.is_file());
    found.sort();
    found
}
