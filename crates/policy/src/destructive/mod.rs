//! Finds the destructive operations of a shell line and where they land.

mod rules;
mod targets;

use std::path::{Path, PathBuf};

use fl_base::paths::resolve_from;

use crate::shell::{
    RedirectOp, ShellWord, SimpleCommand, go, parse_shell, place, program_name, programs,
    uses_option,
};

pub use rules::{DEFAULT_DESTRUCTIVE_RULES, DestructiveReach, DestructiveRule, Operands};
pub use targets::{TargetVerdict, classify_targets};

/// Options of git that come before the subcommand and take a value.
const GIT_VALUE_OPTIONS: [&str; 8] = [
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--config-env",
    "--attr-source",
    "--super-prefix",
];
const SAFE_DEVICES: [&str; 5] = [
    "/dev/null",
    "/dev/stdout",
    "/dev/stderr",
    "/dev/zero",
    "/dev/tty",
];

/// One destructive operation a line would run.
#[derive(Debug, Clone)]
pub struct DestructiveMatch {
    pub rule: &'static DestructiveRule,
    /// The words after the subcommand that are no options, usually paths.
    pub words: Vec<ShellWord>,
    /// Folders the words can be relative to, after `cd` and `git -C`. Relative to the start unless
    /// absolute; `None` is a folder known only at run time.
    pub directories: Vec<Option<PathBuf>>,
}

/// Every destructive operation a shell line would run, in order.
pub fn find_destructive(line: &str) -> Vec<DestructiveMatch> {
    let mut found = Vec::new();
    for command in parse_shell(line).commands {
        found.extend(device_writes(&command));
        for argv in programs(&command.argv) {
            let matches = DEFAULT_DESTRUCTIVE_RULES.iter();
            found.extend(matches.filter_map(|rule| match_rule(rule, &argv, &command.directories)));
        }
    }
    found
}

fn device_writes(command: &SimpleCommand) -> impl Iterator<Item = DestructiveMatch> {
    let targets = command.redirects.iter().filter(|redirect| {
        // `/dev/../dev/sda` and `//dev/sda` are the same disk.
        let path = resolve_from(Path::new("/"), Path::new(&redirect.target));
        redirect.op != RedirectOp::Read
            && redirect.target.starts_with('/')
            && path.starts_with("/dev/")
            && !SAFE_DEVICES.iter().any(|device| path == Path::new(device))
    });
    targets.map(|redirect| DestructiveMatch {
        rule: &rules::DEVICE_RULE,
        words: vec![ShellWord::plain(&redirect.target)],
        directories: command.directories.clone(),
    })
}

fn match_rule(
    rule: &'static DestructiveRule,
    argv: &[ShellWord],
    directories: &[Option<PathBuf>],
) -> Option<DestructiveMatch> {
    let (program, words) = argv.split_first()?;
    if program_name(&program.value) != rule.program {
        return None;
    }
    let (words, moves) = if rule.program == "git" {
        git_options(words)
    } else {
        (words, Vec::new())
    };
    let after = after_subcommand(rule.subcommand, words)?;
    let operands = positionals(after);
    if !is_flagged(rule, words, &operands) {
        return None;
    }
    let operands = match rule.operands {
        Operands::LeadingPaths => {
            let ends = |word: &ShellWord| {
                word.value.starts_with('-') || matches!(word.value.as_str(), "(" | "!")
            };
            find_paths(words)
                .iter()
                .take_while(|word| !ends(word))
                .cloned()
                .collect()
        }
        Operands::Paths | Operands::Tree => operands,
    };
    let directories = directories.iter().map(|start| {
        moves
            .iter()
            .fold(start.clone(), |from, to| go(from.as_deref(), to.clone()))
    });
    Some(DestructiveMatch {
        rule,
        words: operands,
        directories: directories.collect(),
    })
}

/// The words after the options find takes before its paths: `-L`, `-O3`, `-D tree`, `-x` on macOS.
fn find_paths(mut words: &[ShellWord]) -> &[ShellWord] {
    while let Some((word, rest)) = words.split_first() {
        let Some(option) = word.value.strip_prefix('-') else {
            break;
        };
        let is_leading =
            option.starts_with('O') || option.chars().all(|letter| "-EHLPXdfsx".contains(letter));
        words = match option {
            "D" => rest.get(1..).unwrap_or_default(),
            _ if is_leading => rest,
            _ => break,
        };
    }
    words
}

/// The words after the options git takes before its subcommand, and the folders these lead to.
pub(crate) fn git_options(words: &[ShellWord]) -> (&[ShellWord], Vec<Option<PathBuf>>) {
    let mut moves = Vec::new();
    let mut tree = None;
    let mut index = 0;
    while let Some(word) = words.get(index).filter(|word| word.value.starts_with('-')) {
        let value = words.get(index + 1);
        if let Some(path) = word.value.strip_prefix("--work-tree=") {
            let is_known = !word.expands && !word.glob;
            tree = Some(is_known.then(|| PathBuf::from(path)));
        }
        match word.value.as_str() {
            "-C" => moves.extend(value.map(place)),
            "--work-tree" => tree = value.map(place),
            _ => {}
        }
        index += 1 + usize::from(GIT_VALUE_OPTIONS.contains(&word.value.as_str()));
    }
    // The working tree is relative to the folder after every `-C`.
    moves.extend(tree);
    (words.get(index..).unwrap_or_default(), moves)
}

/// The words after the subcommand, or nothing when it is another one. A word right after an option
/// can be its value: `docker --context x rm`.
fn after_subcommand<'a>(subcommand: &[&str], words: &'a [ShellWord]) -> Option<&'a [ShellWord]> {
    let mut rest = words;
    for name in subcommand {
        let mut after_option = false;
        loop {
            let (word, next) = rest.split_first()?;
            rest = next;
            let value = word.value.as_str();
            if value.starts_with('-') {
                after_option = value != "--" && !value.contains('=');
            } else if value == *name {
                break;
            } else if value.starts_with('+') {
                // The toolchain of `cargo +nightly publish`.
            } else if !std::mem::take(&mut after_option) {
                return None;
            }
        }
    }
    Some(rest)
}

fn positionals(words: &[ShellWord]) -> Vec<ShellWord> {
    let end = words
        .iter()
        .position(|word| word.value == "--")
        .unwrap_or(words.len());
    let options_too = words.iter().skip(end + 1);
    let before = words[..end]
        .iter()
        .filter(|word| !word.value.starts_with('-'));
    before.chain(options_too).cloned().collect()
}

fn is_flagged(rule: &DestructiveRule, words: &[ShellWord], operands: &[ShellWord]) -> bool {
    let end = words
        .iter()
        .position(|word| word.value == "--")
        .unwrap_or(words.len());
    let options = &words[..end];
    let has_all = |set: &&[&str]| set.iter().all(|flag| uses_option(options, flag));
    let starts =
        |word: &ShellWord| word.value.len() > 1 && word.value.starts_with(rule.operand_flags);
    rule.flags.is_empty() || rule.flags.iter().any(has_all) || operands.iter().any(starts)
}
