//! Which shell lines only read.

use crate::shell::{RedirectOp, ShellWord, SimpleCommand, parse_shell, program_name, uses_option};

/// Programs that only print what they read.
const READERS: [&str; 32] = [
    "basename", "cat", "cd", "cmp", "cut", "date", "df", "diff", "dirname", "du", "echo", "egrep",
    "false", "fgrep", "grep", "head", "jq", "ls", "nl", "printf", "pwd", "readlink", "realpath",
    "stat", "tail", "test", "tr", "true", "type", "uname", "wc", "which",
];

/// Programs that read unless one of these options is given.
const UNLESS: [(&str, &[&str]); 5] = [
    (
        "find",
        &[
            "-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprint", "-fprint0", "-fprintf",
            "-fls",
        ],
    ),
    ("file", &["-C", "--compile"]),
    ("rg", &["--pre", "--hostname-bin"]),
    ("sort", &["-o", "--output", "--compress-program"]),
    ("tree", &["-o", "-R"]),
];

const GIT_READERS: [&str; 14] = [
    "blame",
    "cat-file",
    "describe",
    "diff",
    "grep",
    "log",
    "ls-files",
    "ls-tree",
    "merge-base",
    "rev-list",
    "rev-parse",
    "shortlog",
    "show",
    "status",
];
const GIT_WRITING_OPTIONS: [&str; 4] = ["--output", "--ext-diff", "-O", "--open-files-in-pager"];
const BRANCH_LISTING: [&str; 7] = ["-a", "-r", "-v", "-vv", "--all", "--list", "--show-current"];

/// Whether every command a shell line would run only reads. Anything that is not certain, such as
/// an unknown program or an open quote, counts as a change.
pub fn is_read_only_command(line: &str) -> bool {
    // Bash does not take a lone CR for a blank, and a continuation can join `$` to `(`.
    if line.replace("\r\n", "\n").contains('\r') {
        return false;
    }
    let mut parts = line.split("\\\n").collect::<Vec<_>>();
    parts.pop();
    if parts.iter().any(|part| !part.ends_with([' ', '\t'])) {
        return false;
    }
    let parsed = parse_shell(line);
    parsed.complete && !parsed.commands.is_empty() && parsed.commands.iter().all(reads)
}

fn reads(command: &SimpleCommand) -> bool {
    let is_harmless = command.redirects.iter().all(|redirect| match redirect.op {
        RedirectOp::Read | RedirectOp::HereString => true,
        RedirectOp::DuplicateOutput if matches!(redirect.target.as_str(), "1" | "2") => true,
        _ => redirect.target == "/dev/null",
    });
    if !command.assignments.is_empty() || !is_harmless {
        return false;
    }
    let Some((first, words)) = command.argv.split_first() else {
        return true;
    };
    // A path could name any script that happens to be called `ls`.
    if first.expands || first.glob || first.value.contains(['/', '\\']) {
        return false;
    }
    let program = program_name(&first.value);
    // A variable could expand to the very option that writes.
    let known = !words.iter().any(|word| word.expands);
    // `-v name[$(cmd)]` runs cmd while bash reads the subscript.
    if matches!(program.as_str(), "test" | "printf") {
        let sets_variable = words.iter().any(|word| word.value.starts_with("-v"));
        if sets_variable || (!known && words.iter().any(|word| word.value.contains('['))) {
            return false;
        }
    }
    if program == "git" {
        return known && git_reads(words);
    }
    match UNLESS.iter().find(|(name, _)| *name == program) {
        Some((_, options)) => known && !uses_any(words, options),
        None => READERS.contains(&program.as_str()),
    }
}

fn uses_any(words: &[ShellWord], options: &[&str]) -> bool {
    options.iter().any(|option| uses_option(words, option))
}

fn git_reads(words: &[ShellWord]) -> bool {
    let mut index = 0;
    // Only these may stand before the subcommand: `-c` could name a program for git to run.
    let rest = loop {
        match words.get(index).map(|word| word.value.as_str()) {
            Some("-C") => index += 2,
            Some("--no-pager") => index += 1,
            _ => break words.get(index..).unwrap_or_default(),
        }
    };
    let Some((subcommand, rest)) = rest.split_first() else {
        return false;
    };
    match subcommand.value.as_str() {
        "branch" => rest
            .iter()
            .all(|word| BRANCH_LISTING.contains(&word.value.as_str())),
        "remote" => rest.iter().all(|word| word.value == "-v"),
        "worktree" | "stash" => rest.first().is_some_and(|word| word.value == "list"),
        name => GIT_READERS.contains(&name) && !uses_any(rest, &GIT_WRITING_OPTIONS),
    }
}
