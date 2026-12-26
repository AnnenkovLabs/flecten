//! Puts the tokens of a line together into the commands it would run.

use super::directories::Directories;
use super::expansions::MAX_DEPTH;
use super::lexer::{Token, lex};
use super::programs::{programs, script};
use super::{ShellParse, ShellWord, SimpleCommand, chars, is_assignment, program_name};

/// Words that group commands and leave the program after them.
const RESERVED: [&str; 14] = [
    "!", "{", "}", "if", "then", "else", "elif", "fi", "while", "until", "do", "done", "esac",
    "time",
];
/// Clauses whose words are data, not a command: `for x in a b`, `case $x in`.
const CLAUSES: [&str; 3] = ["for", "select", "case"];
/// Bytes read for one line, with every nested command read again. Only a line made to nest without
/// end needs more.
const BUDGET: usize = 8 << 20;

/// Splits a shell line into the simple commands it would run.
pub fn parse_shell(source: &str) -> ShellParse {
    let mut parser = Parser {
        commands: Vec::new(),
        budget: BUDGET,
    };
    let complete = parser.parse(source, 0, Directories::new());
    ShellParse {
        commands: parser.commands,
        complete,
    }
}

struct Parser {
    commands: Vec<SimpleCommand>,
    budget: usize,
}

impl Parser {
    /// Adds the commands of `source`; false when it was not understood for certain.
    fn parse(&mut self, source: &str, depth: usize, mut directories: Directories) -> bool {
        if depth > MAX_DEPTH || source.len() > self.budget {
            return false;
        }
        self.budget -= source.len();
        let (tokens, mut complete) = lex(source);
        let mut nested = Vec::new();
        let mut current = SimpleCommand::default();
        for token in tokens {
            match token {
                Token::Word(word) if current.argv.is_empty() && sets_variable(&word.value) => {
                    current.assignments.push(word.value);
                }
                Token::Word(word) => current.argv.push(word),
                Token::Redirect(redirect) => current.redirects.push(redirect),
                Token::Nested(source) => nested.push((source, directories.clone())),
                Token::Operator(operator) => {
                    let command = std::mem::take(&mut current);
                    complete &= self.finish(command, depth, &mut directories);
                    match operator {
                        '(' => directories.open_subshell(),
                        ')' => directories.close_subshell(),
                        _ => {}
                    }
                }
            }
        }
        complete &= self.finish(current, depth, &mut directories);
        for (source, directories) in nested {
            complete &= self.parse(&source, depth + 1, directories);
        }
        complete
    }

    /// Adds one command and the scripts it hands to a shell; false when it was not understood for
    /// certain.
    fn finish(&mut self, mut command: SimpleCommand, depth: usize, at: &mut Directories) -> bool {
        let complete = strip_reserved(&mut command.argv, at);
        // `{ A=1 program; }` sets a variable just as `A=1 program` does.
        let set = command
            .argv
            .iter()
            .take_while(|word| sets_variable(&word.value))
            .count();
        command
            .assignments
            .extend(command.argv.drain(..set).map(|word| word.value));
        if command.argv.is_empty() && command.assignments.is_empty() && command.redirects.is_empty()
        {
            return complete;
        }
        command.directories = at.visited();
        let programs = programs(&command.argv);
        let scripts: Vec<String> = programs
            .iter()
            .filter_map(|argv| script(argv, &command.redirects))
            .collect();
        // A folder change in a script or behind a wrapper such as `env` ends with it.
        let is_own = programs.len() == 1
            || command
                .argv
                .first()
                .is_some_and(|word| matches!(word.value.as_str(), "builtin" | "command"));
        if let Some(program) = programs.last().filter(|_| is_own) {
            at.follow(&program_name(&program[0].value), program);
        }
        drop(programs);
        self.commands.push(command);
        for script in scripts {
            self.parse(&script, depth + 1, at.clone());
        }
        complete
    }
}

/// `is_assignment`, and also `NAME+=value` and `NAME[index]=value`, which only a shell knows.
fn sets_variable(word: &str) -> bool {
    let rest = word.trim_start_matches(chars::is_name_char);
    let is_set = match rest.strip_prefix('[') {
        Some(index) => index.contains("]=") || index.contains("]+="),
        None => rest.starts_with("+="),
    };
    is_assignment(word) || (word.starts_with(chars::is_name_start) && is_set)
}

/// Drops the words that only group commands, such as `then`, `{` and `for x in a b`. False when
/// what is left may not be what bash runs.
fn strip_reserved(argv: &mut Vec<ShellWord>, at: &mut Directories) -> bool {
    let mut complete = true;
    loop {
        let start = reserved(argv);
        let has = |name: &str| argv[..start].iter().any(|word| word.value == name);
        // A function may take the name of a program that is known to do no harm.
        complete &= !has("function");
        if has("esac") {
            at.close_case();
        }
        argv.drain(..start);
        let Some(clause) = argv
            .first()
            .filter(|word| CLAUSES.contains(&word.value.as_str()))
        else {
            return complete;
        };
        if clause.value == "case" && !argv.iter().any(|word| word.value == "esac") {
            at.open_case();
        }
        if argv.get(2).is_none_or(|word| word.value != "do") {
            if start == 0 {
                argv.clear();
            }
            return complete;
        }
        // `for name do program` needs nothing between the name and the program.
        argv.drain(..2);
        complete &= start == 0;
    }
}

/// How many words at the start only group commands: `then`, `{`, `function name`.
fn reserved(argv: &[ShellWord]) -> usize {
    let mut count = 0;
    while let Some(word) = argv.get(count) {
        let has_options = argv
            .get(count + 1)
            .is_some_and(|next| next.value.starts_with('-'));
        match word.value.as_str() {
            // With options `time` is read like any other program that runs one.
            "time" if has_options => break,
            // The name after it is no program.
            "function" => count += 2,
            word if RESERVED.contains(&word) => count += 1,
            _ => break,
        }
    }
    count.min(argv.len())
}
