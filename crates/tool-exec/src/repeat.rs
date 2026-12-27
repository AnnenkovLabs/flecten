//! Finds calls that repeat without progress.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

use fl_base::json::stringify;
use fl_base::strings::{fill, trim};
use fl_base::{prompt, utf16};
use fl_events::{ToolCall, ToolResult};
use fl_ports::StuckKind;
use serde_json::Value;

/// A run ends when a call failed the same way this many times in a row.
pub const HARD_FAILURE_REPEAT_LIMIT: usize = 12;

const FAILURE_THRESHOLD: usize = 3;
const READ_THRESHOLD: usize = 3;
const POLL_THRESHOLD: usize = 4;
const FAILURE_CYCLE: usize = 6;
const READ_CYCLE: usize = 8;

const READ_ONLY_TOOLS: [&str; 8] = [
    "read",
    "media_read",
    "grep",
    "glob",
    "list",
    "lsp",
    "web_search",
    "web_fetch",
];

/// A repetition and what the model is told about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatHit {
    pub kind: StuckKind,
    pub count: usize,
    pub notice: String,
    /// The same failure went on to the limit, so the run has to end.
    pub abort: bool,
}

/// How often the same thing came in a row.
#[derive(Default)]
struct Streak {
    last: Option<u64>,
    count: usize,
}

impl Streak {
    fn push(&mut self, key: u64) -> usize {
        self.count = if self.last == Some(key) {
            self.count + 1
        } else {
            1
        };
        self.last = Some(key);
        self.count
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The last calls, to find two that alternate.
#[derive(Default)]
struct Cycle(VecDeque<u64>);

impl Cycle {
    /// Whether the last `window` calls were two different ones in turn.
    fn push(&mut self, key: u64, window: usize) -> bool {
        self.0.push_back(key);
        if self.0.len() > window {
            self.0.pop_front();
        }
        let calls = &self.0;
        calls.len() == window
            && calls[0] != calls[1]
            && (2..window).all(|index| calls[index] == calls[index % 2])
    }
}

fn signature(parts: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

fn text<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name)?.as_str()
}

/// The folder and the command of a call that runs a shell line and waits for it.
fn shell_command(call: &ToolCall) -> Option<(&str, &str)> {
    let args = &call.args;
    let runs = match call.name.as_str() {
        "bash" => args.get("background") != Some(&Value::Bool(true)),
        "terminal" => text(args, "op") == Some("run"),
        _ => false,
    };
    let command = text(args, "command").filter(|_| runs)?;
    Some((trim(text(args, "cwd").unwrap_or(".")), trim(command)))
}

/// Names a call by its tool and arguments.
fn call_key(call: &ToolCall) -> u64 {
    match shell_command(call) {
        Some(command) => signature((&call.name, command)),
        None => signature((&call.name, stringify(&call.args))),
    }
}

/// Whether a call only looks at something, so the same answer again brings nothing new.
fn is_poll(call: &ToolCall) -> bool {
    let operation = text(&call.args, "operation").or_else(|| text(&call.args, "op"));
    match call.name.as_str() {
        "jobs" => {
            operation.is_none_or(|name| matches!(name, "wait" | "output" | "list" | "status"))
        }
        "terminal" => matches!(operation, Some("read" | "list" | "status")),
        "worker" => operation == Some("status"),
        "task" => matches!(operation, Some("list" | "status" | "wait")),
        "bash" => match operation {
            Some("read" | "list" | "status" | "output" | "wait") => true,
            _ => shell_command(call).is_some(),
        },
        name => READ_ONLY_TOOLS.contains(&name),
    }
}

fn failure_code(result: &ToolResult) -> Option<i64> {
    let code = result.data.as_ref()?.get("exitCode")?.as_i64()?;
    (!result.ok && code != 0).then_some(code)
}

/// Finds a model that goes in circles: the same failure, read or poll again and again, or two calls
/// in turn. It only ever adds a notice to the newest result, so the cached prefix stays.
pub struct CommandRepeatTracker {
    poll_threshold: usize,
    shell: Streak,
    failures: Streak,
    reads: Streak,
    polls: Streak,
    failure_cycle: Cycle,
    read_cycle: Cycle,
}

impl Default for CommandRepeatTracker {
    fn default() -> Self {
        Self::new(POLL_THRESHOLD)
    }
}

impl CommandRepeatTracker {
    /// `poll_threshold`: identical answers of a poll in a row that count as no progress.
    pub fn new(poll_threshold: usize) -> Self {
        Self {
            poll_threshold,
            shell: Streak::default(),
            failures: Streak::default(),
            reads: Streak::default(),
            polls: Streak::default(),
            failure_cycle: Cycle::default(),
            read_cycle: Cycle::default(),
        }
    }

    /// Takes a finished call; the calls of a run come in order.
    pub fn observe(&mut self, call: &ToolCall, result: &ToolResult) -> Option<RepeatHit> {
        let key = call_key(call);
        let is_shell = shell_command(call).is_some();
        let exit_code = failure_code(result).filter(|_| is_shell);
        if let Some(code) = exit_code {
            let count = self.shell.push(signature((key, code)));
            if count >= FAILURE_THRESHOLD {
                return Some(RepeatHit {
                    kind: StuckKind::ShellRepeat,
                    count,
                    notice: fill(
                        &prompt!("loop/repeated-command-failure.md", trim),
                        &[
                            ("count", &count.to_string()),
                            ("exitCode", &code.to_string()),
                        ],
                    )
                    .into_owned(),
                    abort: count >= HARD_FAILURE_REPEAT_LIMIT,
                });
            }
        } else if is_shell {
            self.shell.reset();
        }
        self.repeated_read(call, result, key)
            .or_else(|| self.repeated_poll(call, result, key))
            .or_else(|| self.repeated_failure(call, result, key, exit_code))
            .or_else(|| self.failure_cycle(result, key))
            .or_else(|| self.read_cycle(call, result, key))
    }

    fn repeated_read(
        &mut self,
        call: &ToolCall,
        result: &ToolResult,
        key: u64,
    ) -> Option<RepeatHit> {
        if !matches!(call.name.as_str(), "read" | "media_read") {
            self.reads.reset();
            return None;
        }
        let count = result.ok.then(|| self.reads.push(key))?;
        hit(StuckKind::ReadRepeat, count, READ_THRESHOLD, || {
            format!(
                "You have called read with the exact same arguments {count} times in a row. Reuse the content already in context or read a different range."
            )
        })
    }

    fn repeated_poll(
        &mut self,
        call: &ToolCall,
        result: &ToolResult,
        key: u64,
    ) -> Option<RepeatHit> {
        if matches!(call.name.as_str(), "read" | "media_read") || !result.ok || !is_poll(call) {
            self.polls.reset();
            return None;
        }
        let count = self.polls.push(signature((key, trim(&result.output))));
        hit(StuckKind::PollRepeat, count, self.poll_threshold, || {
            format!(
                "Tool \"{}\" returned the exact same output {count} times in a row with no progress. Stop polling with identical arguments, inspect the state differently, or move on.",
                call.name
            )
        })
    }

    fn repeated_failure(
        &mut self,
        call: &ToolCall,
        result: &ToolResult,
        key: u64,
        exit_code: Option<i64>,
    ) -> Option<RepeatHit> {
        if result.ok {
            self.failures.reset();
            return None;
        }
        if exit_code.is_some() {
            return None;
        }
        let count = self.failures.push(failure_signature(result, key));
        let hit = hit(StuckKind::ToolErrorRepeat, count, FAILURE_THRESHOLD, || {
            format!(
                "Tool \"{}\" has failed identically {count} times in a row. Step back, inspect the root cause, and change your approach instead of retrying the same arguments.",
                call.name
            )
        })?;
        Some(RepeatHit {
            abort: count >= HARD_FAILURE_REPEAT_LIMIT,
            ..hit
        })
    }

    fn failure_cycle(&mut self, result: &ToolResult, key: u64) -> Option<RepeatHit> {
        let alternates = self
            .failure_cycle
            .push(failure_signature(result, key), FAILURE_CYCLE);
        if result.ok || !alternates {
            return None;
        }
        self.failure_cycle.0.clear();
        hit(StuckKind::OscillatingCycle, FAILURE_CYCLE / 2, 0, || {
            "Detected a repeating 2-step failure loop across recent tool calls. Pause, reconsider the assumptions behind your last edit/command, and try a different strategy.".into()
        })
    }

    fn read_cycle(&mut self, call: &ToolCall, result: &ToolResult, key: u64) -> Option<RepeatHit> {
        if !result.ok || !is_poll(call) {
            self.read_cycle.0.clear();
            return None;
        }
        let seen = signature((key, trim(&result.output)));
        if !self.read_cycle.push(seen, READ_CYCLE) {
            return None;
        }
        self.read_cycle.0.clear();
        hit(StuckKind::OscillatingCycle, READ_CYCLE / 2, 0, || {
            format!(
                "Detected a repeating 2-step read-only tool loop with identical outputs across {READ_CYCLE} consecutive calls. Reuse the information already gathered and take a concrete next step instead of alternating the same queries."
            )
        })
    }
}

fn failure_signature(result: &ToolResult, key: u64) -> u64 {
    let error = result.error.as_deref().unwrap_or("fail");
    signature((key, (!result.ok).then(|| utf16::head(error, 120))))
}

fn hit(
    kind: StuckKind,
    count: usize,
    threshold: usize,
    notice: impl FnOnce() -> String,
) -> Option<RepeatHit> {
    (count >= threshold).then(|| RepeatHit {
        kind,
        count,
        notice: format!("<system-reminder>{}</system-reminder>", notice()),
        abort: false,
    })
}
