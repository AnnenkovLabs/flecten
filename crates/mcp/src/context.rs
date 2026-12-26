//! Resources and prompts as text for the model, within a token budget.

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::markdown::{Field, markdown_data, markdown_value};
use fl_base::{Error, Result, utf16};
use fl_proto::str_enum;
use serde::Serialize;

use crate::catalog::{McpPromptResult, McpResourceContent, get_prompt, read_resource};
use crate::client::Client;
use crate::connection::McpConnection;
use crate::problem::MCP_FAILED;
use crate::result::block_text;

const DEFAULT_CONTEXT_TOKENS: u64 = 4000;
const CHARS_PER_TOKEN: usize = 4;
const TRUNCATION_MARKER: &str = "\n\n[MCP context truncated to token budget]";
const NO_ROOM: &str = "MCP context unavailable: token budget cannot include source metadata.";

str_enum!(McpContextKind { Resource = "resource", Prompt = "prompt" });

/// A resource or prompt ready for a message to the model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpContextResult {
    pub server: String,
    pub kind: McpContextKind,
    /// The address of the resource or the name of the prompt.
    pub reference: String,
    pub text: String,
    pub tokens: u64,
    pub truncated: bool,
    /// Always true: the text is written by the server.
    pub untrusted: bool,
}

struct Budgeted {
    text: String,
    truncated: bool,
}

// ponytail: a coarse 4 characters per token; swap in the context tokenizer when exact accounting or
// text outside of Latin matters.
fn estimate(text: &str) -> u64 {
    utf16::len(text).div_ceil(CHARS_PER_TOKEN) as u64
}

fn truncate(text: &str, max_chars: usize) -> Budgeted {
    if utf16::len(text) <= max_chars {
        return Budgeted {
            text: text.to_owned(),
            truncated: false,
        };
    }
    let marker = utf16::head(TRUNCATION_MARKER, max_chars);
    let kept = utf16::head(text, max_chars - utf16::len(marker));
    Budgeted {
        text: format!("{kept}{marker}"),
        truncated: true,
    }
}

/// Keeps room for the metadata and the closing fence before the content is cut.
fn context_data(title: &str, fields: &[Field<'_>], text: &str, budget_tokens: u64) -> Budgeted {
    let max_chars = (budget_tokens.max(1) as usize).saturating_mul(CHARS_PER_TOKEN);
    let full = markdown_data(title, fields, text);
    if utf16::len(&full) <= max_chars {
        return Budgeted {
            text: full,
            truncated: false,
        };
    }
    let value_limit = (max_chars / (fields.len() * 4)).max(8);
    let compact: Vec<Field<'_>> = fields
        .iter()
        .map(|(name, value)| {
            let value = value
                .as_ref()
                .map(|value| match utf16::len(value) > value_limit {
                    true => format!("{}...", utf16::head(value, value_limit)),
                    false => value.clone(),
                });
            (*name, value)
        })
        .collect();
    let render = |length: usize| {
        markdown_data(
            title,
            &compact,
            &format!("{}{TRUNCATION_MARKER}", utf16::head(text, length)),
        )
    };
    let (mut low, mut high) = (0, utf16::len(text).min(max_chars));
    while low < high {
        let middle = (low + high).div_ceil(2);
        if utf16::len(&render(middle)) <= max_chars {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    let bounded = render(low);
    if utf16::len(&bounded) > max_chars {
        return Budgeted {
            truncated: true,
            ..truncate(NO_ROOM, max_chars)
        };
    }
    Budgeted {
        text: bounded,
        truncated: true,
    }
}

fn result(
    server: &str,
    kind: McpContextKind,
    reference: &str,
    budgeted: Budgeted,
) -> McpContextResult {
    McpContextResult {
        server: server.to_owned(),
        kind,
        reference: reference.to_owned(),
        tokens: estimate(&budgeted.text),
        text: budgeted.text,
        truncated: budgeted.truncated,
        untrusted: true,
    }
}

fn some(value: &str) -> Option<String> {
    Some(value.to_owned())
}

impl McpConnection {
    fn offering(&self, what: &str) -> Result<Arc<Client>> {
        let client = self
            .client()
            .ok_or_else(|| Error::new(MCP_FAILED, "MCP server is not connected"))?;
        if self.catalogs().is_none() {
            let text = format!("MCP server \"{}\" does not expose {what}", self.id());
            return Err(Error::new(MCP_FAILED, text));
        }
        Ok(client)
    }

    fn context_budget(&self) -> u64 {
        self.config()
            .shared()
            .context_tokens
            .unwrap_or(DEFAULT_CONTEXT_TOKENS)
    }

    /// Reads a resource for the model.
    pub(crate) async fn resource_context(&self, uri: &str) -> Result<McpContextResult> {
        let contents = read_resource(&*self.offering("resources")?, uri).await?;
        Ok(render_resource_context(
            self.id(),
            uri,
            &contents,
            self.context_budget(),
        ))
    }

    /// Fills a prompt for the model.
    pub(crate) async fn prompt_context(
        &self,
        name: &str,
        arguments: JsonObject,
    ) -> Result<McpContextResult> {
        let prompt = get_prompt(&*self.offering("prompts")?, name, arguments).await?;
        Ok(render_prompt_context(
            self.id(),
            name,
            &prompt,
            self.context_budget(),
        ))
    }
}

fn render_resource_context(
    server: &str,
    uri: &str,
    contents: &[McpResourceContent],
    budget_tokens: u64,
) -> McpContextResult {
    let body: Vec<String> = contents.iter().map(McpResourceContent::to_text).collect();
    let mime_type = contents
        .iter()
        .find_map(|content| content.mime_type.clone());
    let fields = [
        ("Server", some(server)),
        ("Resource URI", some(uri)),
        ("MIME type", mime_type),
        ("Trust", some("untrusted")),
    ];
    let budgeted = context_data("MCP resource", &fields, &body.join("\n\n"), budget_tokens);
    result(server, McpContextKind::Resource, uri, budgeted)
}

fn render_prompt_context(
    server: &str,
    name: &str,
    prompt: &McpPromptResult,
    budget_tokens: u64,
) -> McpContextResult {
    let messages: Vec<String> = prompt
        .messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let role = markdown_value(&message.role);
            format!(
                "### Message {}\n\n- Role: {role}\n\n{}",
                index + 1,
                block_text(&message.content)
            )
        })
        .collect();
    let fields = [
        ("Server", some(server)),
        ("Prompt name", some(name)),
        ("Trust", some("untrusted")),
        ("Description", prompt.description.clone()),
    ];
    let budgeted = context_data("MCP prompt", &fields, &messages.join("\n\n"), budget_tokens);
    result(server, McpContextKind::Prompt, name, budgeted)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(text: &str) -> McpResourceContent {
        serde_json::from_value(json!({"uri": "file:///a", "mimeType": "text/plain", "text": text}))
            .unwrap()
    }

    #[test]
    fn a_resource_names_its_source_and_says_it_is_not_trusted() {
        let result = render_resource_context("docs", "file:///a", &[text("hello")], 4000);
        assert_eq!(
            result.text,
            "## MCP resource\n\n- Server: `docs`\n- Resource URI: `file:///a`\n- MIME type: `text/plain`\n- Trust: `untrusted`\n\n```text\nhello\n```"
        );
        assert!(!result.truncated && result.untrusted);
        assert_eq!(result.tokens, estimate(&result.text));
    }

    #[test]
    fn a_long_resource_is_cut_inside_its_block() {
        let result = render_resource_context("docs", "file:///a", &[text(&"😀".repeat(5000))], 100);
        assert!(result.truncated);
        assert!(utf16::len(&result.text) <= 400);
        assert!(
            result
                .text
                .ends_with("[MCP context truncated to token budget]\n```")
        );
        assert!(result.text.contains("- Trust: `untrusted`"));
    }

    #[test]
    fn a_budget_without_room_for_the_source_says_so() {
        let result = render_resource_context("docs", "file:///a", &[text(&"a".repeat(500))], 5);
        assert!(result.truncated);
        assert!(utf16::len(&result.text) <= 20);
        let result = render_resource_context("docs", "file:///a", &[text(&"a".repeat(500))], 20);
        assert_eq!(result.text, NO_ROOM);
    }

    #[test]
    fn binary_content_is_only_named() {
        let blob: McpResourceContent =
            serde_json::from_value(json!({"uri": "file:///a", "blob": "YWJj"})).unwrap();
        let result = render_resource_context("docs", "file:///a", &[blob], 4000);
        assert!(
            result
                .text
                .contains("[blob application/octet-stream, 3 bytes]")
        );
    }

    #[test]
    fn a_prompt_lists_its_messages_with_their_roles() {
        let prompt: McpPromptResult = serde_json::from_value(json!({
            "description": "Greets",
            "messages": [
                {"role": "user", "content": {"type": "text", "text": "Hi"}},
                {"role": "assistant", "content": {"type": "resource", "resource": {"uri": "a", "text": "Doc"}}}
            ]
        }))
        .unwrap();
        let result = render_prompt_context("docs", "greet", &prompt, 4000);
        assert!(
            result
                .text
                .contains("- Prompt name: `greet`\n- Trust: `untrusted`\n- Description: `Greets`")
        );
        assert!(result.text.contains(
            "### Message 1\n\n- Role: `user`\n\nHi\n\n### Message 2\n\n- Role: `assistant`\n\nDoc"
        ));
    }
}
