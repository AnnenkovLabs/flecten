//! How a command typed into a shell tells its end: a mark of its own, its exit code and a line
//! break or colon.

use std::ops::Range;

use super::shell::ShellKind;

/// Where the end of a command stands in the output, and its exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCompletion {
    /// Bytes of the mark with its code and terminator.
    pub range: Range<usize>,
    pub exit_code: i64,
}

/// What to type so that `shell` runs `command` and then prints `marker` with the exit code.
pub fn command_with_completion(command: &str, shell: &str, marker: &str) -> String {
    let crlf = || command.replace("\r\n", "\n").replace('\n', "\r\n");
    match ShellKind::of(shell) {
        ShellKind::Cmd => format!("{}\r\necho {marker}%errorlevel%:\r\n", crlf()),
        // LASTEXITCODE keeps its value across cmdlets, so only `$?` tells about this command.
        ShellKind::PowerShell => format!(
            "{}\r\n$__liquidCode = if ($?) {{ 0 }} else {{ 1 }}; Write-Output (\"{marker}\" + $__liquidCode + \":\")\r\n",
            crlf()
        ),
        ShellKind::Fish => format!("{command}\nprintf '\\n%s%s\\n' '{marker}' $status\n"),
        ShellKind::Nu => {
            format!("{command}\nprint $\"\\n{marker}($env.LAST_EXIT_CODE? | default 0)\\n\"\n")
        }
        // The shell parses the trailer with the command, so a child that reads the keyboard never
        // gets it. A brace group keeps changes of folder, variables and functions.
        _ => format!("{{\n{command}\n}}; printf '\\n{marker}%s\\n' \"$?\"\n"),
    }
}

/// The end of the command in `text`. An echo of the typed command or a part of the mark is none.
pub fn command_completion(text: &str, marker: &str) -> Option<CommandCompletion> {
    text.match_indices(marker).find_map(|(start, _)| {
        let value = &text[start + marker.len()..];
        let sign = usize::from(value.starts_with('-'));
        let digits = value[sign..].bytes().take_while(u8::is_ascii_digit).count();
        let (code, rest) = value.split_at(sign + digits);
        let terminator = [":", "\n", "\r\n"]
            .into_iter()
            .find(|end| rest.starts_with(end))?;
        let exit_code = code.parse().ok()?;
        let end = start + marker.len() + code.len() + terminator.len();
        Some(CommandCompletion {
            range: start..end,
            exit_code,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARK: &str = "__DONE_1__";

    #[test]
    fn finds_only_a_complete_mark() {
        let find = |text: &str| command_completion(text, MARK);
        assert_eq!(find("echo __DONE_1__%s"), None);
        assert_eq!(find("__DONE_1__"), None);
        assert_eq!(find("__DONE_1__12"), None);
        assert_eq!(find("__DONE_1__12\r"), None);
        assert_eq!(find("__DONE_1__-\n"), None);
        assert_eq!(
            find("printf __DONE_1__%s\nout\n__DONE_1__-7\r\n$ "),
            Some(CommandCompletion {
                range: 24..38,
                exit_code: -7
            })
        );
        assert_eq!(
            find("__DONE_1__0: x"),
            Some(CommandCompletion {
                range: 0..12,
                exit_code: 0
            })
        );
    }

    #[test]
    fn every_shell_gets_its_own_trailer() {
        let typed = |shell: &str| command_with_completion("a\nb", shell, MARK);
        assert_eq!(
            typed("/bin/bash"),
            "{\na\nb\n}; printf '\\n__DONE_1__%s\\n' \"$?\"\n"
        );
        assert_eq!(
            typed("fish"),
            "a\nb\nprintf '\\n%s%s\\n' '__DONE_1__' $status\n"
        );
        assert_eq!(
            typed("C:\\x\\CMD.EXE"),
            "a\r\nb\r\necho __DONE_1__%errorlevel%:\r\n"
        );
        assert_eq!(
            typed("pwsh"),
            "a\r\nb\r\n$__liquidCode = if ($?) { 0 } else { 1 }; Write-Output (\"__DONE_1__\" + $__liquidCode + \":\")\r\n"
        );
        assert_eq!(
            typed("nu"),
            "a\nb\nprint $\"\\n__DONE_1__($env.LAST_EXIT_CODE? | default 0)\\n\"\n"
        );
    }
}
