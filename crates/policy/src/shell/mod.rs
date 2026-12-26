//! Reads a POSIX shell line the way bash would, without running or expanding anything, so that the
//! rules reason about programs and their arguments instead of matching text.

mod chars;
mod directories;
mod expansions;
mod lexer;
mod parser;
mod paths;
mod programs;
mod ssh;

use std::path::PathBuf;

pub use parser::parse_shell;
pub use paths::shell_paths;
pub use ssh::{SshResources, ssh_resources};

pub(crate) use directories::{go, place};
pub(crate) use programs::programs;

/// One word of a command after quote removal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellWord {
    /// Expansions stay literal: `$HOME` remains `$HOME`.
    pub value: String,
    /// The word holds `$`, `~` or a substitution: its value is known only at run time.
    pub expands: bool,
    /// The word holds an unquoted `*`, `?` or `[`.
    pub glob: bool,
    /// The home folder at the start is all that expands.
    pub home: bool,
}

impl ShellWord {
    /// A word whose value is final.
    pub fn plain(value: &str) -> Self {
        Self {
            value: value.into(),
            ..Self::default()
        }
    }

    /// Any value at all, as the file names `find` puts in place of `{}`.
    pub(crate) fn unknown(value: &str) -> Self {
        Self {
            value: value.into(),
            expands: true,
            ..Self::default()
        }
    }
}

/// What stands between a command and a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectOp {
    /// `>`
    Write,
    /// `>>`
    Append,
    /// `>|`
    Clobber,
    /// `<`
    Read,
    /// `<>`
    ReadWrite,
    /// `<<` and `<<-`
    Heredoc,
    /// `<<<`
    HereString,
    /// `>&`, which also writes a file when its target is no number
    DuplicateOutput,
    /// `<&`
    DuplicateInput,
    /// `&>`
    WriteBoth,
    /// `&>>`
    AppendBoth,
}

/// A redirection of one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellRedirect {
    pub op: RedirectOp,
    /// The file, the text of a here-string or the word that ends a here-document.
    pub target: String,
    /// The text of a here-document.
    pub body: Option<String>,
}

/// One program with its arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimpleCommand {
    pub argv: Vec<ShellWord>,
    /// `NAME=value` before the program.
    pub assignments: Vec<String>,
    pub redirects: Vec<ShellRedirect>,
    /// Folders the command may run in: where the line started and what each `cd` before it named.
    /// Relative to the start unless absolute; `None` is a folder known only at run time.
    pub directories: Vec<Option<PathBuf>>,
}

/// The commands a line would run, those in `$(...)`, backticks, subshells and `sh -c` included.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellParse {
    pub commands: Vec<SimpleCommand>,
    /// False when the line was not understood for certain, as with an open quote.
    pub complete: bool,
}

/// Whether a word before the program sets a variable: `NAME=value`.
pub fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(chars::is_name_start) && name.chars().all(chars::is_name_char)
    })
}

/// The name of a program word in lowercase: `/usr/bin/RM.exe` becomes `rm`.
pub fn program_name(word: &str) -> String {
    let name = word
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .to_lowercase();
    match name.strip_suffix(".exe") {
        Some(name) => name.to_owned(),
        None => name,
    }
}

/// Whether `words` set `option`. Sees clusters (`-uo out`) and the abbreviated long options that
/// getopt and git accept; an option of more letters after one dash, as in `find`, counts whole.
pub(crate) fn uses_option(words: &[ShellWord], option: &str) -> bool {
    words.iter().any(|word| {
        let word = word.value.as_str();
        if option.starts_with("--") {
            let name = word.split('=').next().unwrap_or(word);
            return name.len() > 2 && option.starts_with(name);
        }
        if option.len() > 2 {
            return word == option;
        }
        word.starts_with('-') && !word.starts_with("--") && word.contains(&option[1..])
    })
}
