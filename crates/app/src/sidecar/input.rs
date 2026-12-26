//! The commands that come in: from the program that started this process and from those attached.

use std::sync::Arc;

use fl_base::{Abort, task};
use fl_exec::Parent;
use fl_ports::CommandInput;
use fl_session_host::{BrokerClient, InputLine, LineReader};
use tokio::io::AsyncRead;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use super::output::{Output, Sink};

/// What this process has to do next, in the order it came. It waits here until the project is open.
pub(super) enum Incoming {
    Line(String, Sink),
    /// Another process came and wants to be greeted.
    Attached(BrokerClient),
}

pub(super) type Lines = UnboundedReceiver<Incoming>;

/// Queues the lines of `input`. Its end stops the process, in order unless the starter crashed.
pub(super) fn read_lines(
    input: Box<dyn AsyncRead + Send + Unpin>,
    output: Arc<Output>,
    lines: UnboundedSender<Incoming>,
    stop: Abort,
) {
    let parent = Parent::current();
    let read = async move {
        let sink = Sink::Local(output);
        let mut reader = LineReader::new(input);
        while let Some(line) = reader.next().await {
            match line {
                InputLine::Text(line) | InputLine::Tail(line) => {
                    if !line.trim().is_empty() {
                        let _ = lines.send(Incoming::Line(line, sink.clone()));
                    }
                }
                InputLine::Oversize => sink.refuse("command exceeds 4 MiB"),
            }
        }
        parent.end_if_it_died();
        stop.cancel();
    };
    task::spawn("input", Box::pin(read));
}

/// Reads a command; a line that is none is answered at once.
pub(super) fn parse(
    line: &str,
    sink: &Sink,
    is_known: impl FnOnce(&str) -> bool,
) -> Option<CommandInput> {
    let Ok(command) = fl_base::json::parse(line) else {
        sink.refuse("command is not valid JSON");
        return None;
    };
    let Ok(command) = CommandInput::parse(command) else {
        sink.refuse("command needs a valid type");
        return None;
    };
    if !is_known(command.kind()) {
        let message = format!("unknown command: {}", command.kind());
        sink.reject(command.request_id(), &message);
        return None;
    }
    Some(command)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::output::testing::Written;
    use super::*;

    #[test]
    fn a_line_that_is_no_command_is_answered() {
        let written = Written::default();
        let sink = Sink::Local(Output::new(Box::new(written.clone())));
        let read = |line: &str| parse(line, &sink, |name| name == "hello").is_some();
        assert!(read(r#"{"type":"hello"}"#));
        assert!(written.messages().is_empty());
        for (line, message) in [
            ("{", "command is not valid JSON"),
            ("[]", "command needs a valid type"),
            (r#"{"type":1}"#, "command needs a valid type"),
            (r#"{"type":"eval"}"#, "unknown command: eval"),
        ] {
            assert!(!read(line));
            let error = json!({ "type": "error", "code": "invalid_input", "message": message });
            assert_eq!(written.messages(), [error]);
        }
        // Who asks waits for an answer of its own.
        assert!(!read(r#"{"type":"eval","requestId":"r"}"#));
        let answer = &written.messages()[0];
        assert_eq!(
            (&answer["requestId"], &answer["ok"]),
            (&json!("r"), &json!(false))
        );
    }

    #[tokio::test]
    async fn lines_wait_in_order_and_the_end_of_the_input_stops_the_process() {
        let written = Written::default();
        let output = Output::new(Box::new(written.clone()));
        let long = "x".repeat(4 * 1024 * 1024 + 1);
        let input = std::io::Cursor::new(format!("one\r\n\n{long}\ntwo\nlast"));
        let (queue, mut lines) = tokio::sync::mpsc::unbounded_channel();
        let stop = Abort::new();
        read_lines(Box::new(input), output, queue, stop.clone());
        stop.cancelled().await;
        let mut read = Vec::new();
        while let Some(Incoming::Line(line, _)) = lines.recv().await {
            read.push(line);
        }
        assert_eq!(read, ["one", "two", "last"]);
        assert_eq!(written.messages()[0]["message"], "command exceeds 4 MiB");
    }
}
