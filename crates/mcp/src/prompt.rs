//! What the system prompt says about the connected servers: their guidance and their catalogs.

use fl_base::markdown::{markdown_data, markdown_value};
use fl_base::strings::{fill, shared_limit, trim};
use fl_base::{prompt, utf16};

use crate::catalog::{McpPrompt, McpResource, McpResourceTemplate};

const MAX_INSTRUCTIONS: usize = 8000;
const MAX_TOTAL_INSTRUCTIONS: usize = 24_000;
/// What every server keeps of its guidance, however many are connected.
const MIN_INSTRUCTIONS: usize = 200;
const SHORTENED: &str = "... [shortened]";
const MAX_CATALOG_DESCRIPTION: usize = 240;
pub(crate) const CATALOG_BUDGET: usize = 4000;

/// What one server tells the model about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpInstructions {
    pub server: String,
    pub text: String,
}

/// Every server that gives guidance is named here; `space` is what the texts share.
fn render_within(entries: &[McpInstructions], space: usize) -> Option<String> {
    let given: Vec<(&str, &str)> = entries
        .iter()
        .map(|entry| (entry.server.as_str(), trim(&entry.text)))
        .filter(|(_, text)| !text.is_empty())
        .collect();
    if given.is_empty() {
        return None;
    }
    let lengths: Vec<usize> = given.iter().map(|(_, text)| utf16::len(text)).collect();
    let limit = shared_limit(&lengths, space).map_or(MAX_INSTRUCTIONS, |share| {
        share.clamp(MIN_INSTRUCTIONS, MAX_INSTRUCTIONS)
    });
    let mut lines = vec![
        "# MCP server guidance".to_owned(),
        String::new(),
        prompt!("mcp-instructions.md", trim).into_owned(),
    ];
    for ((server, text), length) in given.into_iter().zip(lengths) {
        let fields = [
            ("Server", Some(server.to_owned())),
            ("Authority", Some("advisory".to_owned())),
        ];
        let shortened;
        let text = if length > limit {
            shortened = format!("{}{SHORTENED}", utf16::head(text, limit));
            &shortened
        } else {
            text
        };
        lines.push(String::new());
        lines.push(markdown_data("Server guidance", &fields, text));
    }
    Some(lines.join("\n"))
}

/// The guidance of the servers for the system prompt.
pub fn render_mcp_instructions(entries: &[McpInstructions]) -> Option<String> {
    render_within(entries, MAX_TOTAL_INSTRUCTIONS)
}

/// The guidance within `chars`, down to the opening of each server's text.
pub fn fit_mcp_instructions(entries: &[McpInstructions], chars: usize) -> String {
    let least = render_within(entries, 0).unwrap_or_default();
    let space = chars
        .saturating_sub(utf16::len(&least))
        .min(MAX_TOTAL_INSTRUCTIONS);
    render_within(entries, space).unwrap_or_default()
}

/// The lists of one server.
pub(crate) struct CatalogEntry<'a> {
    pub server: &'a str,
    pub resources: &'a [McpResource],
    pub templates: &'a [McpResourceTemplate],
    pub prompts: &'a [McpPrompt],
}

struct Lines(Vec<String>);

impl Lines {
    fn new(heading: &str) -> Self {
        Self(vec![heading.to_owned()])
    }

    fn field(mut self, name: &str, value: Option<&str>) -> Self {
        self.0
            .extend(value.map(|value| format!("- {name}: {}", markdown_value(value))));
        self
    }

    fn description(self, value: Option<&str>) -> Self {
        self.field(
            "Description",
            value.map(|value| utf16::head(trim(value), MAX_CATALOG_DESCRIPTION)),
        )
    }

    fn text(self) -> String {
        self.0.join("\n")
    }
}

fn resource_text(resource: &McpResource, brief: bool) -> String {
    let lines = Lines::new("### Resource").field("Resource URI", Some(&resource.uri));
    if brief {
        return lines.text();
    }
    lines
        .field("Name", Some(&resource.name))
        .field("MIME type", resource.mime_type.as_deref())
        .description(resource.description.as_deref())
        .text()
}

fn template_text(template: &McpResourceTemplate, brief: bool) -> String {
    let lines =
        Lines::new("### Resource template").field("URI template", Some(&template.uri_template));
    if brief {
        return lines.text();
    }
    lines
        .field("Name", Some(&template.name))
        .field("MIME type", template.mime_type.as_deref())
        .description(template.description.as_deref())
        .text()
}

fn prompt_text(prompt: &McpPrompt, brief: bool) -> String {
    let full = |text: &Option<String>| text.clone().filter(|_| !brief);
    let mut lines = Lines::new("### Prompt")
        .field("Name", Some(&prompt.name))
        .description(full(&prompt.description).as_deref());
    for argument in prompt.arguments.iter().flatten() {
        lines.0.push("#### Argument".to_owned());
        lines = lines
            .field("Name", Some(&argument.name))
            .field(
                "Required",
                Some(if argument.required == Some(true) {
                    "true"
                } else {
                    "false"
                }),
            )
            .description(full(&argument.description).as_deref());
    }
    lines.text()
}

/// Whole entries when all fit, else addresses and names only, and a count of what is left.
pub(crate) fn render_catalogs(entries: &[CatalogEntry<'_>], budget: usize) -> Option<String> {
    let (text, omitted) = catalog_text(entries, budget, false);
    if omitted == 0 {
        text
    } else {
        catalog_text(entries, budget, true).0
    }
}

fn catalog_text(
    entries: &[CatalogEntry<'_>],
    budget: usize,
    brief: bool,
) -> (Option<String>, usize) {
    let mut lines = vec![
        "# MCP catalogs".to_owned(),
        String::new(),
        prompt!("mcp-catalogs.md", trim).into_owned(),
    ];
    let more = |count: usize| {
        fill(
            &prompt!("mcp-catalogs-more.md", trim),
            &[("count", &count.to_string())],
        )
        .into_owned()
    };
    let mut used = utf16::len(&lines.join("\n"));
    if brief {
        used += utf16::len(&more(99_999)) + 2;
    }
    let (mut included, mut omitted) = (0, 0);
    for entry in entries {
        // Prompts are few, and only the catalog names them.
        let items = entry.prompts.iter().map(|item| prompt_text(item, brief));
        let items = items
            .chain(
                entry
                    .templates
                    .iter()
                    .map(|item| template_text(item, brief)),
            )
            .chain(
                entry
                    .resources
                    .iter()
                    .map(|item| resource_text(item, brief)),
            );
        let block = |contents: &str| {
            let fields = [
                ("Server", Some(entry.server.to_owned())),
                ("Trust", Some("untrusted".to_owned())),
            ];
            markdown_data("Server catalog", &fields, contents)
        };
        let mut contents = String::new();
        for item in items {
            let separator = if contents.is_empty() { "" } else { "\n\n" };
            let candidate = format!("{contents}{separator}{item}");
            if used + utf16::len(&block(&candidate)) + 2 > budget {
                omitted += 1;
            } else {
                contents = candidate;
                included += 1;
            }
        }
        if !contents.is_empty() {
            let block = block(&contents);
            used += utf16::len(&block) + 2;
            lines.extend([String::new(), block]);
        }
    }
    if omitted > 0 {
        lines.extend([String::new(), more(omitted)]);
    }
    ((included + omitted > 0).then(|| lines.join("\n")), omitted)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn guidance(server: &str, text: &str) -> McpInstructions {
        McpInstructions {
            server: server.into(),
            text: text.into(),
        }
    }

    #[test]
    fn servers_without_guidance_are_not_named() {
        assert_eq!(render_mcp_instructions(&[guidance("a", " \n")]), None);
        let text =
            render_mcp_instructions(&[guidance("a", ""), guidance("b", " Use b. ")]).unwrap();
        assert!(text.starts_with("# MCP server guidance\n\n"));
        assert!(text.ends_with("- Server: `b`\n- Authority: `advisory`\n\n```text\nUse b.\n```"));
        assert!(!text.contains("`a`"));
    }

    #[test]
    fn a_long_text_gives_way_and_a_short_one_stays_whole() {
        let entries = [
            guidance("long", &"x".repeat(9000)),
            guidance("short", "keep me"),
        ];
        let text = render_mcp_instructions(&entries).unwrap();
        assert!(text.contains(&format!("{}{SHORTENED}", "x".repeat(8000))));
        assert!(text.contains("keep me"));
        let fitted = fit_mcp_instructions(&entries, 2000);
        assert!(utf16::len(&fitted) <= 2000, "{}", utf16::len(&fitted));
        assert!(fitted.contains("keep me") && fitted.contains(SHORTENED));
        assert!(fit_mcp_instructions(&entries, 0).contains(&"x".repeat(200)));
    }

    fn resources(count: usize) -> Vec<McpResource> {
        (0..count)
            .map(|index| {
                serde_json::from_value(json!({
                    "uri": format!("file:///{index}"), "name": format!("n{index}"), "description": "d".repeat(300)
                }))
                .unwrap()
            })
            .collect()
    }

    fn catalog(resources: &[McpResource], prompts: &[McpPrompt], budget: usize) -> Option<String> {
        render_catalogs(
            &[CatalogEntry {
                server: "docs",
                resources,
                templates: &[],
                prompts,
            }],
            budget,
        )
    }

    #[test]
    fn a_small_catalog_is_whole() {
        assert_eq!(catalog(&[], &[], 4000), None);
        let text = catalog(&resources(1), &[], 4000).unwrap();
        assert!(
            text.contains(
                "### Resource\n- Resource URI: `file:///0`\n- Name: `n0`\n- Description: `"
            )
        );
        assert!(text.contains(&"d".repeat(240)) && !text.contains(&"d".repeat(241)));
    }

    #[test]
    fn a_large_catalog_keeps_addresses_and_counts_the_rest() {
        let prompts: Vec<McpPrompt> = serde_json::from_value(json!([
            {"name": "greet", "description": "Greets", "arguments": [{"name": "who", "required": true}]}
        ]))
        .unwrap();
        let text = catalog(&resources(200), &prompts, 4000).unwrap();
        assert!(utf16::len(&text) <= 4000, "{}", utf16::len(&text));
        assert!(text.contains(
            "### Prompt\n- Name: `greet`\n#### Argument\n- Name: `who`\n- Required: `true`"
        ));
        assert!(!text.contains("Description"));
        let shown = text.matches("### Resource").count();
        assert!(shown > 20 && text.contains(&(200 - shown).to_string()));
    }
}
