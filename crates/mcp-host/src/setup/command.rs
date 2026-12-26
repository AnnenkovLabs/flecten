//! A pasted command line.

use std::borrow::Cow;
use std::path::Path;

use fl_proto::mcp::McpDraft;
use indexmap::IndexMap;

use super::adders::adder_drafts;
use super::name::docker_run;
use super::source::{DraftContext, ServerSource, server_draft};

const PROGRAMS: &str = "npx bunx pnpx pnpm yarn npm node bun deno uvx uv pipx python python3 \
    docker podman go dotnet java jbang";

/// Doubles the backslashes of Windows paths, which a POSIX lexer would eat.
pub(crate) fn keep_backslashes(text: &str) -> String {
    let mut out = String::new();
    let mut single = false;
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        out.push(char);
        if char == '\'' {
            single = !single;
        } else if char == '\\' && !single && !matches!(chars.peek(), Some('"' | '\n' | '\r')) {
            out.push('\\');
        }
    }
    out
}

fn literal(text: &str) -> Cow<'_, str> {
    if cfg!(windows) {
        keep_backslashes(text).into()
    } else {
        text.into()
    }
}

/// Drafts of one command line, or nothing when the text is not one.
pub(crate) fn command_drafts(text: &str, context: &mut DraftContext<'_>) -> Option<Vec<McpDraft>> {
    let line = context.shell.command_line(&literal(text))?;
    if line.redirected {
        return None;
    }
    let mut words = line.words;
    let mut assignments = line.assignments;
    // Behind a copied prompt `$` the lexer no longer sees assignments as such.
    if words.first().is_some_and(|word| word == "$") {
        words.remove(0);
        while words
            .first()
            .is_some_and(|word| context.shell.is_assignment(word))
        {
            assignments.push(words.remove(0));
        }
    }
    if let Some(added) = adder_drafts(&words, context) {
        return Some(added);
    }
    let (command, args) = words.split_first()?;
    let path = Path::new(command).is_absolute()
        || ["./", "../", "~/"].iter().any(|s| command.starts_with(s));
    let known = !args.is_empty()
        && (PROGRAMS
            .split_whitespace()
            .any(|program| program == command)
            || (context.which)(command));
    if !path && !known {
        return None;
    }
    let mut env: IndexMap<String, String> = assignments
        .iter()
        .map(|assignment| {
            let (key, value) = assignment.split_once('=').unwrap_or((assignment, ""));
            (key.to_owned(), value.to_owned())
        })
        .collect();
    if command == "docker" || command == "podman" {
        for name in docker_run(args).1 {
            env.entry(name.to_owned()).or_default();
        }
    }
    let source = ServerSource {
        command: Some(command.clone()),
        args: args.to_vec(),
        env,
        ..ServerSource::default()
    };
    Some(server_draft(source, context).into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::keep_backslashes;

    #[test]
    fn windows_paths_keep_their_backslashes() {
        assert_eq!(
            keep_backslashes(r#"a C:\Users\me "x \" y" 'C:\z'"#),
            r#"a C:\\Users\\me "x \" y" 'C:\z'"#
        );
    }
}
