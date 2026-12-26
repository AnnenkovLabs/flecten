//! The files a line names.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fl_base::paths::resolve_from;
use fl_ports::expand_home;

use super::{RedirectOp, ShellWord, parse_shell, ssh_resources};

const SAFE_DEVICES: [&str; 5] = [
    "/dev/null",
    "/dev/stdout",
    "/dev/stderr",
    "/dev/zero",
    "nul",
];
/// Commands inside `ssh -o ProxyCommand=...` are followed this deep.
const MAX_DEPTH: usize = 8;

/// The paths outside the reach of a relative name that a line names: absolute ones, those below
/// the home folder, those that start with `./` and those with a `..` part, made absolute against
/// `cwd`. What only the run tells is left to the sandbox of the system.
pub fn shell_paths(command: &str, cwd: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    collect(command, cwd, 0, &mut paths);
    let mut seen = HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
    paths
}

fn collect(command: &str, cwd: &Path, depth: usize, paths: &mut Vec<PathBuf>) {
    for command in parse_shell(command).commands {
        let words = match ssh_resources(&command.argv) {
            Some(ssh) => {
                for local in ssh.commands.iter().filter(|_| depth < MAX_DEPTH) {
                    collect(local, cwd, depth + 1, paths);
                }
                ssh.files
            }
            None => command.argv.iter().skip(1).filter_map(certain).collect(),
        };
        let is_file = |op| !matches!(op, RedirectOp::Heredoc | RedirectOp::HereString);
        let targets = command
            .redirects
            .into_iter()
            .filter(|redirect| is_file(redirect.op));
        let words = words.into_iter().chain(command.assignments);
        for word in words.chain(targets.map(|redirect| redirect.target)) {
            let path = word
                .split_once('=')
                .map_or(word.as_str(), |(_, value)| value);
            paths.extend(file(path, cwd));
        }
    }
}

/// The part of a word that is known: of a pattern the folder before its first wildcard.
fn certain(word: &ShellWord) -> Option<String> {
    if word.expands && !word.home {
        return None;
    }
    if !word.glob {
        return Some(word.value.clone());
    }
    let fixed = &word.value[..word.value.find(['*', '?', '[']).unwrap_or(word.value.len())];
    Some(fixed[..=fixed.rfind('/')?].to_owned())
}

fn file(word: &str, cwd: &Path) -> Option<PathBuf> {
    let path = expand_home(word);
    let goes_up = word.split(['/', '\\']).any(|part| part == "..");
    let is_named =
        path.is_absolute() || goes_up || word.starts_with("./") || word.starts_with(".\\");
    let is_safe = SAFE_DEVICES.contains(&word.to_lowercase().as_str()) || word.contains('\0');
    (is_named && !is_safe).then(|| resolve_from(cwd, &path))
}
