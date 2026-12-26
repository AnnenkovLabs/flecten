//! The lossless text of a page. The smaller transcript for the summarizer is another input.

use fl_base::markdown::{markdown_code, markdown_data, markdown_value};
use fl_events::Message;

/// Every message of a page in full.
pub fn archive_transcript(page: u32, messages: &[Message]) -> String {
    let mut sections = vec![format!("# Page {page} transcript")];
    for (index, message) in messages.iter().enumerate() {
        let number = index + 1;
        match message {
            Message::User(turn) => {
                sections.push(markdown_data(
                    &format!("{number}. user"),
                    &[],
                    &turn.content,
                ));
                if let Some(words) = &turn.memory_source
                    && *words != turn.content
                {
                    let title = "Original user message (verbatim)";
                    sections.push(markdown_data(title, &[], words));
                }
            }
            Message::Tool(result) => {
                let status = if result.is_error == Some(true) {
                    "failure"
                } else {
                    "success"
                };
                sections.push(markdown_data(
                    &format!("{number}. tool"),
                    &[
                        ("Name", Some(result.name.clone())),
                        ("Tool call identifier", Some(result.tool_call_id.clone())),
                        ("Status", Some(status.to_owned())),
                    ],
                    &result.content,
                ));
            }
            Message::Assistant(turn) => {
                sections.push(markdown_data(
                    &format!("{number}. assistant"),
                    &[],
                    &turn.content,
                ));
                if !turn.reasoning.is_empty() {
                    sections.push(markdown_data("Reasoning", &[], &turn.reasoning));
                }
                for call in &turn.tool_calls {
                    let args = match &call.args {
                        serde_json::Value::Null => "{}".to_owned(),
                        args => fl_base::json::stringify_pretty(args),
                    };
                    sections.push(format!(
                        "### Tool call\n- Name: {}\n- Tool call identifier: {}\n\n{}",
                        markdown_value(&call.name),
                        markdown_value(&call.id),
                        markdown_code(&args, "json")
                    ));
                }
            }
        }
    }
    sections.join("\n\n")
}
