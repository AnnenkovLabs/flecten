//! Reads the command line of an MCP server that was pasted as shell text.

use fl_mcp_host::setup::{CommandLine, ShellReader};
use fl_policy::{is_assignment, parse_shell};

pub(crate) struct ShellWords;

impl ShellReader for ShellWords {
    fn command_line(&self, text: &str) -> Option<CommandLine> {
        let mut parsed = parse_shell(text);
        if !parsed.complete || parsed.commands.len() != 1 {
            return None;
        }
        let command = parsed.commands.pop()?;
        Some(CommandLine {
            assignments: command.assignments,
            words: command.argv.into_iter().map(|word| word.value).collect(),
            redirected: !command.redirects.is_empty(),
        })
    }

    fn is_assignment(&self, word: &str) -> bool {
        is_assignment(word)
    }
}
