//! The program around the code of the model: its helper functions, and how it hands back a value or
//! an error.

use fl_base::json::quote;

/// Starts a line of the pipes that is a message and no output.
pub(super) const RPC_PREFIX: &str = "__FLECTEN_RPC__:";

const HEAD: &str = include_str!("runner-head.js");
const FOOT: &str = include_str!("runner-foot.js");

/// A script ready to be written to `name`.
pub(super) struct Runner {
    pub source: String,
    name: String,
    /// Line of the source on which the code of the model starts, counted from 1.
    first_line: usize,
}

impl Runner {
    pub fn new(code: &str, name: String) -> Self {
        // The constants take three lines.
        let first_line = 3 + HEAD.lines().count() + 1;
        let (prefix, file) = (quote(RPC_PREFIX), quote(&name));
        let source = format!(
            "const RPC_PREFIX = {prefix};\nconst RUNNER_BASENAME = {file};\nconst FIRST_LINE = {first_line};\n{HEAD}{code}\n{FOOT}"
        );
        Self {
            source,
            name,
            first_line,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The errors of the interpreter with the lines of the code of the model.
    pub fn remap(&self, errors: &str) -> String {
        let marker = format!("{}:", self.name);
        let mut parts = errors.split(&marker);
        let mut text = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            let digits = part.bytes().take_while(u8::is_ascii_digit).count();
            let line = part[..digits].parse::<usize>().ok();
            match line.and_then(|line| line.checked_sub(self.first_line)) {
                Some(before) => {
                    text += &format!("snippet:{}{}", before + 1, &part[digits..]);
                }
                None => {
                    text += &marker;
                    text += part;
                }
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::Runner;

    #[test]
    fn errors_point_at_the_code_of_the_model() {
        let runner = Runner::new("first();\nsecond();", "run-1.ts".to_owned());
        let lines: Vec<&str> = runner.source.lines().collect();
        assert_eq!(lines[runner.first_line - 1], "first();");
        let second = runner.first_line + 1;
        assert_eq!(
            runner.remap(&format!(
                "bad\n at /tmp/run-1.ts:{second}:4\n at /tmp/run-1.ts:2:1"
            )),
            "bad\n at /tmp/snippet:2:4\n at /tmp/run-1.ts:2:1"
        );
        assert_eq!(runner.remap("run-1.ts: gone"), "run-1.ts: gone");
    }
}
