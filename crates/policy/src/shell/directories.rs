//! Where the commands of a line run after the `cd` before them.

use std::path::{Path, PathBuf};

use fl_base::paths::home_dir;
use fl_ports::expand_home;

use super::ShellWord;

/// Past this many folders of one line the rest counts as unknown.
const MAX_VISITED: usize = 64;

/// The folders a line went through so far. A `cd` can fail and the line go on, so each command may
/// run in any of them.
#[derive(Clone)]
pub(super) struct Directories {
    /// One more for each open subshell, whose `cd` ends with it.
    scopes: Vec<Scope>,
}

#[derive(Clone)]
struct Scope {
    /// `None` is a folder known only at run time.
    current: Option<PathBuf>,
    previous: Option<PathBuf>,
    /// Folders `popd` goes back to.
    stack: Vec<Option<PathBuf>>,
    visited: Vec<Option<PathBuf>>,
    /// Open `case` clauses: the `)` after their patterns ends no subshell.
    cases: usize,
}

impl Directories {
    pub fn new() -> Self {
        let start = Some(PathBuf::new());
        let visited = vec![start.clone()];
        let scope = Scope {
            current: start,
            previous: None,
            stack: Vec::new(),
            visited,
            cases: 0,
        };
        Self {
            scopes: vec![scope],
        }
    }

    pub fn open_subshell(&mut self) {
        if let Some(scope) = self.scopes.last() {
            self.scopes.push(Scope {
                cases: 0,
                ..scope.clone()
            });
        }
    }

    pub fn close_subshell(&mut self) {
        if self.scopes.len() > 1 && self.scopes.last().is_some_and(|scope| scope.cases == 0) {
            self.scopes.pop();
        }
    }

    pub fn open_case(&mut self) {
        self.scope().cases += 1;
    }

    pub fn close_case(&mut self) {
        let cases = &mut self.scope().cases;
        *cases = cases.saturating_sub(1);
    }

    pub fn visited(&self) -> Vec<Option<PathBuf>> {
        self.scopes
            .last()
            .map(|scope| scope.visited.clone())
            .unwrap_or_default()
    }

    /// Follows a program that changes the folder: `cd`, `pushd` or `popd`.
    pub fn follow(&mut self, program: &str, argv: &[ShellWord]) {
        let scope = self.scope();
        let target = argv
            .iter()
            .skip(1)
            .find(|word| word.value == "-" || !word.value.starts_with('-'));
        let next = match (program, target) {
            ("popd", _) => scope.stack.pop().flatten(),
            ("pushd", None) => {
                let top = scope.stack.pop().flatten();
                scope.stack.push(scope.current.clone());
                top
            }
            ("cd" | "chdir", None) => Some(home_dir()),
            ("cd" | "chdir", Some(word)) if word.value == "-" => scope.previous.clone(),
            ("cd" | "chdir" | "pushd", Some(word)) => {
                if program == "pushd" {
                    scope.stack.push(scope.current.clone());
                }
                go(scope.current.as_deref(), place(word))
            }
            _ => return,
        };
        scope.previous = std::mem::replace(&mut scope.current, next.clone());
        if !scope.visited.contains(&next) {
            let is_full = scope.visited.len() >= MAX_VISITED;
            scope.visited.push(next.filter(|_| !is_full));
        }
    }

    fn scope(&mut self) -> &mut Scope {
        if self.scopes.is_empty() {
            *self = Self::new();
        }
        let last = self.scopes.len() - 1;
        &mut self.scopes[last]
    }
}

/// The path a word names, or nothing when only the run tells.
pub(crate) fn place(word: &ShellWord) -> Option<PathBuf> {
    if word.home && !word.glob {
        return Some(expand_home(&word.value));
    }
    (!word.expands && !word.glob).then(|| PathBuf::from(&word.value))
}

/// Where `cd to` leads from a folder; an absolute path leads there from an unknown one too.
pub(crate) fn go(from: Option<&Path>, to: Option<PathBuf>) -> Option<PathBuf> {
    let to = to?;
    if to.is_absolute() {
        return Some(to);
    }
    Some(from?.join(to))
}
