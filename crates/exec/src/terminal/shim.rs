//! Programs that Windows can start only through its command processor.

use fl_base::{Error, Result};

use super::host::{Host, windows_path, with_host};
use crate::process::CommandLine;

/// The command line of a program. On Windows a program is looked up on `PATH`, and a `.cmd` or
/// `.bat` file runs through `cmd` with every argument escaped, so that nothing in it is read as
/// a command.
pub fn spawn_command_spec(command: &str, args: &[String]) -> Result<CommandLine> {
    with_host(|host| spec(command, args, host))
}

fn spec(command: &str, args: &[String], host: &Host<'_>) -> Result<CommandLine> {
    if !host.windows() {
        return Ok(CommandLine::new(command, args.to_vec()));
    }
    let resolved = Some(command)
        .filter(|command| !command.contains(['/', '\\']))
        .and_then(host.which)
        .unwrap_or_else(|| command.to_owned());
    let file = resolved.rsplit(['/', '\\']).next().unwrap_or_default();
    let is_batch = file.rsplit_once('.').is_some_and(|(_, extension)| {
        extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
    });
    if !is_batch {
        return Ok(CommandLine::new(resolved, args.to_vec()));
    }
    let program = normalize(&resolved);
    if [&program]
        .into_iter()
        .chain(args)
        .any(|part| part.contains(['\0', '\r', '\n']))
    {
        return Err(Error::invalid(
            "Windows batch command arguments cannot contain control line breaks",
        ));
    }
    let processor = host.text("ComSpec").unwrap_or_else(|| {
        host.system_root().map_or_else(
            || "cmd.exe".to_owned(),
            |root| windows_path(&root, &["System32", "cmd.exe"]),
        )
    });
    // The files npm writes hand their arguments to `cmd` once more.
    let lower = program.to_lowercase();
    let twice = lower.contains("\\node_modules\\.bin\\") && lower.ends_with(".cmd");
    let line = [escape_meta(&program)]
        .into_iter()
        .chain(args.iter().map(|argument| escape_argument(argument, twice)))
        .collect::<Vec<_>>()
        .join(" ");
    let mut args = ["/d", "/s", "/c"].map(str::to_owned).to_vec();
    args.push(format!("\"{line}\""));
    Ok(CommandLine {
        program: processor,
        args,
        verbatim: true,
        script: None,
    })
}

fn escape_meta(value: &str) -> String {
    const META: &str = "()[]%!^\"`<>&|;, *?";
    let mut escaped = String::with_capacity(value.len());
    for char in value.chars() {
        if META.contains(char) {
            escaped.push('^');
        }
        escaped.push(char);
    }
    escaped
}

fn escape_argument(value: &str, twice: bool) -> String {
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for char in value.chars() {
        match char {
            '\\' => slashes += 1,
            // Backslashes before a quote are doubled, and the quote gets its own.
            '"' => {
                quoted.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        quoted.push(char);
    }
    quoted.push_str(&"\\".repeat(slashes));
    quoted.push('"');
    let once = escape_meta(&quoted);
    if twice { escape_meta(&once) } else { once }
}

/// A Windows path with backslashes and without empty, `.` and `..` parts.
fn normalize(path: &str) -> String {
    let path = path.replace('/', "\\");
    let root = path.len() - path.trim_start_matches('\\').len();
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('\\') {
        match part {
            "" | "." => {}
            // Nothing is above a drive.
            ".." if parts.last().is_some_and(|last| last.ends_with(':')) => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    format!("{}{}", "\\".repeat(root.min(2)), parts.join("\\"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::host::{Environment, System};

    fn build(command: &str, args: &[&str], env: &[(&str, &str)]) -> Result<CommandLine> {
        let env: Environment = env
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.into()))
            .collect();
        let host = Host {
            system: System::Windows,
            env: &env,
            is_file: &|_| true,
            which: &|name| (name == "npx").then(|| "C:\\Program Files\\nodejs\\npx.cmd".to_owned()),
        };
        let args: Vec<String> = args.iter().map(|&argument| argument.to_owned()).collect();
        spec(command, &args, &host)
    }

    #[test]
    fn a_program_starts_directly() {
        let direct = build("C:\\tools\\git.exe", &["a b"], &[]).unwrap();
        assert_eq!(
            direct,
            CommandLine::new("C:\\tools\\git.exe", vec!["a b".to_owned()])
        );
        assert_eq!(build("unknown", &[], &[]).unwrap().program, "unknown");
        assert!(!build("C:\\dir.cmd\\tool", &[], &[]).unwrap().verbatim);
    }

    #[test]
    fn a_batch_file_runs_escaped_through_the_command_processor() {
        let line = build(
            "npx",
            &["-y", "a&b", "say \"hi\"", "end\\"],
            &[("comspec", "C:\\Windows\\System32\\cmd.exe")],
        )
        .unwrap();
        assert!(line.verbatim);
        assert_eq!(line.program, "C:\\Windows\\System32\\cmd.exe");
        assert_eq!(line.args[..3], ["/d", "/s", "/c"]);
        assert_eq!(
            line.args[3],
            "\"C:\\Program^ Files\\nodejs\\npx.cmd ^\"-y^\" ^\"a^&b^\" ^\"say^ \\^\"hi\\^\"^\" ^\"end\\\\^\"\""
        );
    }

    #[test]
    fn a_file_of_npm_is_escaped_twice() {
        let line = build(
            "C:/app/node_modules/.bin/tool.cmd",
            &["a&b"],
            &[("SystemRoot", "C:\\Windows\\")],
        )
        .unwrap();
        assert_eq!(line.program, "C:\\Windows\\System32\\cmd.exe");
        assert_eq!(
            line.args[3],
            "\"C:\\app\\node_modules\\.bin\\tool.cmd ^^^\"a^^^&b^^^\"\""
        );
    }

    #[test]
    fn a_line_break_cannot_start_a_second_command() {
        let error = build("npx", &["a\r\ndel x"], &[]).unwrap_err();
        assert_eq!(
            error.message,
            "Windows batch command arguments cannot contain control line breaks"
        );
    }

    #[test]
    fn normalizes_windows_paths() {
        assert_eq!(normalize("C:/a//b/./c/../d.cmd"), "C:\\a\\b\\d.cmd");
        assert_eq!(
            normalize("\\\\server\\share\\x.cmd"),
            "\\\\server\\share\\x.cmd"
        );
        assert_eq!(normalize("..\\x.cmd"), "..\\x.cmd");
        assert_eq!(normalize("C:\\..\\x.cmd"), "C:\\x.cmd");
    }
}
