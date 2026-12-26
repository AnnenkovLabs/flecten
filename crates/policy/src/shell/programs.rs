//! Looks through programs that only run another program, such as `sudo` or `xargs`.

use std::borrow::Cow;

use super::{RedirectOp, ShellRedirect, ShellWord, program_name, uses_option};

/// How a program that runs another one reads what stands before it.
struct Wrapper {
    name: &'static str,
    /// Letters of the options that take a value.
    letters: &'static str,
    /// Long options that take the next word as their value.
    long: &'static [&'static str],
    /// Words of its own before the program.
    operands: usize,
    /// `NAME=value` may stand before the program.
    assignments: bool,
}

const fn wrapper(
    name: &'static str,
    letters: &'static str,
    long: &'static [&'static str],
) -> Wrapper {
    Wrapper {
        name,
        letters,
        long,
        operands: 0,
        assignments: false,
    }
}

const WRAPPERS: [Wrapper; 21] = [
    Wrapper {
        assignments: true,
        ..wrapper(
            "sudo",
            "aCcDghpRrTtUu",
            &[
                "chdir",
                "chroot",
                "close-from",
                "command-timeout",
                "group",
                "host",
                "login-class",
                "other-user",
                "prompt",
                "role",
                "type",
                "user",
            ],
        )
    },
    wrapper("doas", "Cu", &[]),
    wrapper("pkexec", "", &["user"]),
    Wrapper {
        assignments: true,
        ..wrapper("env", "aCPSu", &["argv0", "chdir", "split-string", "unset"])
    },
    wrapper("nice", "n", &["adjustment"]),
    wrapper("nohup", "", &[]),
    wrapper("setsid", "", &[]),
    wrapper("command", "", &[]),
    wrapper("builtin", "", &[]),
    wrapper("exec", "a", &[]),
    wrapper("coproc", "", &[]),
    wrapper("busybox", "", &[]),
    Wrapper {
        operands: 1,
        ..wrapper("timeout", "ks", &["kill-after", "signal"])
    },
    wrapper("time", "fo", &["format", "output"]),
    wrapper("stdbuf", "eio", &["error", "input", "output"]),
    wrapper("unbuffer", "", &[]),
    wrapper(
        "ionice",
        "cnPpu",
        &["class", "classdata", "pgid", "pid", "uid"],
    ),
    wrapper(
        "xargs",
        "adEIJLnPRSs",
        &[
            "arg-file",
            "delimiter",
            "max-args",
            "max-chars",
            "max-procs",
            "process-slot-var",
        ],
    ),
    wrapper("caffeinate", "tw", &[]),
    wrapper("chronic", "", &[]),
    wrapper("toybox", "", &[]),
];

const SHELLS: [&str; 8] = ["sh", "bash", "zsh", "dash", "ksh", "mksh", "ash", "fish"];
const FIND_EXEC: [&str; 4] = ["-exec", "-execdir", "-ok", "-okdir"];
/// shortcut: deeper chains such as sixty-five times `sudo` are cut, raise it if one ever matters.
const MAX_PROGRAMS: usize = 64;

impl Wrapper {
    /// The words of the program that `argv` runs.
    fn inner<'a>(&self, argv: &'a [ShellWord]) -> &'a [ShellWord] {
        let mut operands = self.operands;
        let mut options = true;
        let mut index = 1;
        while let Some(word) = argv.get(index) {
            let value = word.value.as_str();
            if options && value == "--" {
                options = false;
            } else if options && value.starts_with('-') {
                index += usize::from(self.takes_value(value));
            } else if self.assignments && value.contains('=') {
            } else if operands > 0 {
                operands -= 1;
                options = false;
            } else {
                break;
            }
            index += 1;
        }
        argv.get(index..).unwrap_or_default()
    }

    /// Whether the word after `option` belongs to it.
    fn takes_value(&self, option: &str) -> bool {
        if let Some(name) = option.strip_prefix("--") {
            return self.long.iter().any(|long| long.starts_with(name));
        }
        let mut letters = option.chars().skip(1);
        letters.any(|letter| self.letters.contains(letter)) && letters.next().is_none()
    }
}

/// Every program `argv` runs, from the outside in: `sudo env A=1 rm x` gives itself,
/// `env A=1 rm x` and `rm x`. The commands of `find -exec` count too.
pub(crate) fn programs(argv: &[ShellWord]) -> Vec<Cow<'_, [ShellWord]>> {
    programs_within(argv, MAX_PROGRAMS)
}

fn programs_within(argv: &[ShellWord], limit: usize) -> Vec<Cow<'_, [ShellWord]>> {
    let mut found: Vec<Cow<'_, [ShellWord]>> = Vec::new();
    let mut next = argv;
    while !next.is_empty() && found.len() < limit {
        let argv = std::mem::take(&mut next);
        found.push(Cow::Borrowed(argv));
        let name = program_name(&argv[0].value);
        let wrapper = WRAPPERS.iter().find(|wrapper| wrapper.name == name);
        let inner = wrapper
            .map(|wrapper| wrapper.inner(argv))
            .unwrap_or_default();
        let commands = match name.as_str() {
            // The words xargs reads stand at the end of its command, and nobody knows them yet.
            "xargs" if !inner.is_empty() => vec![[inner, &[ShellWord::unknown("{}")]].concat()],
            "find" => find_commands(argv),
            _ => {
                next = inner;
                continue;
            }
        };
        for command in commands {
            let programs = programs_within(&command, limit - found.len());
            found.extend(
                programs
                    .into_iter()
                    .map(|program| Cow::Owned(program.into_owned())),
            );
        }
    }
    found
}

fn find_commands(words: &[ShellWord]) -> Vec<Vec<ShellWord>> {
    let mut commands = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if !FIND_EXEC.contains(&word.value.as_str()) {
            continue;
        }
        let mut command: Vec<ShellWord> = Vec::new();
        for word in words.by_ref() {
            let ends_list =
                word.value == "+" && command.last().is_some_and(|last| last.value == "{}");
            if word.value == ";" || ends_list {
                break;
            }
            // `{}` stands for every file that is visited.
            let expands = word.expands || word.value.contains("{}");
            command.push(ShellWord {
                expands,
                ..word.clone()
            });
        }
        commands.push(command);
    }
    commands
}

/// The text a program runs as a shell script: `sh -c text`, `sh <<END`, `eval text`, `env -S text`.
pub(super) fn script(argv: &[ShellWord], redirects: &[ShellRedirect]) -> Option<String> {
    let name = program_name(&argv.first()?.value);
    match name.as_str() {
        "eval" => {
            let words = &argv[1..];
            let skip = usize::from(words.first().is_some_and(|word| word.value == "--"));
            Some(join("", &words[skip..]))
        }
        "env" => split_string(argv),
        name if SHELLS.contains(&name) => shell_script(argv, redirects),
        _ => None,
    }
}

fn join(first: &str, words: &[ShellWord]) -> String {
    words
        .iter()
        .fold(first.to_owned(), |text, word| text + " " + &word.value)
}

fn shell_script(argv: &[ShellWord], redirects: &[ShellRedirect]) -> Option<String> {
    let mut takes_script = false;
    let mut reads_input = false;
    let mut index = 1;
    while let Some(word) = argv.get(index) {
        let value = word.value.as_str();
        index += 1;
        if value == "--" || value == "-" {
            break;
        }
        if let Some(long) = value.strip_prefix("--") {
            if let Some(script) = long.strip_prefix("command=") {
                return Some(script.to_owned());
            }
            takes_script |= long == "command";
            index += usize::from(matches!(long, "rcfile" | "init-file"));
        } else if let Some(letters) = value.strip_prefix('-') {
            takes_script |= letters.contains('c');
            reads_input |= letters.contains('s');
            index += usize::from(letters.contains(['o', 'O']));
        } else if let Some(letters) = value
            .strip_prefix('+')
            .filter(|letters| !letters.is_empty())
        {
            index += usize::from(letters.contains(['o', 'O']));
        } else {
            index -= 1;
            break;
        }
    }
    if takes_script {
        return Some(argv.get(index)?.value.clone());
    }
    if argv.get(index).is_some() && !reads_input {
        // The words after a script file are its own, but one that looks like a script is judged too.
        let flag = argv
            .iter()
            .position(|word| matches!(word.value.as_str(), "-c" | "-lc"))?;
        return Some(argv.get(flag + 1)?.value.clone());
    }
    redirects
        .iter()
        .rev()
        .find_map(|redirect| match redirect.op {
            RedirectOp::HereString => Some(redirect.target.clone()),
            RedirectOp::Heredoc => redirect.body.clone(),
            _ => None,
        })
}

/// `env -S "rm -rf" x` splits the text into words and adds the rest.
fn split_string(argv: &[ShellWord]) -> Option<String> {
    let env = WRAPPERS.iter().find(|wrapper| wrapper.name == "env")?;
    let mut index = 1;
    while let Some(word) = argv.get(index) {
        let value = word.value.as_str();
        index += 1;
        if uses_option(std::slice::from_ref(word), "--split-string") {
            return Some(match value.split_once('=') {
                Some((_, text)) => join(text, &argv[index..]),
                None => join("", &argv[index..]),
            });
        }
        if let Some((_, text)) = value.split_once('S').filter(|_| is_cluster(value)) {
            return Some(join(text, &argv[index..]));
        }
        if !value.starts_with('-') && !value.contains('=') {
            return None;
        }
        index += usize::from(value.starts_with('-') && env.takes_value(value));
    }
    None
}

fn is_cluster(option: &str) -> bool {
    option.starts_with('-') && !option.starts_with("--")
}
