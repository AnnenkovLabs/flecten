//! The `module` tool.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::{self, JsonObject};
use fl_base::markdown::markdown_data;
use fl_base::{BoxFuture, Error, Result, schema, utf16};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{ArgumentIssue, ArgumentStep, Tool, ToolContext, ToolSpec};
use fl_proto::modules::module_id;
use serde::Serialize;
use serde_json::{Value, json};

use crate::runtime::ModuleRuntime;

const TIMEOUT: Duration = Duration::from_secs(300);
const PAGE_SIZE: usize = 12;
/// UTF-16 units of a guide in one answer.
const READ_UNITS: usize = 12_000;

/// Fields of the operations: required ones, then optional ones.
const OPERATIONS: [(&str, &[&str], &[&str]); 7] = [
    ("list", &[], &["capability", "offset"]),
    ("activate", &["name"], &[]),
    ("deactivate", &["name"], &[]),
    ("status", &[], &[]),
    ("tools", &["name"], &["offset"]),
    ("call", &["name", "tool", "arguments"], &[]),
    ("read", &["name", "resource"], &["offset"]),
];

pub(crate) fn module_tool(runtime: ModuleRuntime) -> Arc<dyn Tool> {
    let spec = specification(&schema!("tools/module.json"));
    Arc::new(ModuleTool {
        spec,
        runtime,
        timeout: Some(TIMEOUT),
    })
}

pub(crate) fn inspection_tool(runtime: ModuleRuntime) -> Arc<dyn Tool> {
    let spec = specification(&schema!("tools/module.inspection.json"));
    Arc::new(ModuleTool {
        spec,
        runtime,
        timeout: None,
    })
}

#[allow(clippy::expect_used)]
fn specification(text: &str) -> ToolSpec {
    ToolSpec::parse(text).expect("the schema is part of the program")
}

struct ModuleTool {
    spec: ToolSpec,
    runtime: ModuleRuntime,
    timeout: Option<Duration>,
}

impl Tool for ModuleTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    /// The advertised schema joins the fields of all operations; each accepts only its own.
    fn refine(&self, args: Value) -> Result<Value, Vec<ArgumentIssue>> {
        let known = OPERATIONS
            .iter()
            .find(|(name, ..)| args.get("operation") == Some(&json!(name)));
        let (Some((_, required, optional)), Some(fields)) = (known, args.as_object()) else {
            return Err(vec![issue(vec![step("operation")], "Invalid operation")]);
        };
        let missing = required.iter().filter(|name| !fields.contains_key(**name));
        let mut issues: Vec<ArgumentIssue> = missing
            .map(|name| issue(vec![step(name)], "Required"))
            .collect();
        let allowed =
            |key: &str| key == "operation" || required.contains(&key) || optional.contains(&key);
        let unknown: Vec<String> = fields.keys().filter(|key| !allowed(key)).cloned().collect();
        if !unknown.is_empty() {
            let message = format!("Unrecognized key: {}", unknown.join(", "));
            issues.push(ArgumentIssue {
                path: Vec::new(),
                message,
                unknown_keys: unknown,
            });
        }
        if let Some(Err(invalid)) = field(&args, "name").map(|name| module_id(name, "", "name")) {
            issues.push(issue(vec![step("name")], &invalid.message));
        }
        if issues.is_empty() {
            Ok(args)
        } else {
            Err(issues)
        }
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        self.timeout
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let runtime = self.runtime.clone();
        Box::pin(async move { runtime.execute(args, context).await })
    }
}

fn step(name: &str) -> ArgumentStep {
    ArgumentStep::Key(name.to_owned())
}

fn issue(path: Vec<ArgumentStep>, message: &str) -> ArgumentIssue {
    ArgumentIssue {
        path,
        message: message.to_owned(),
        unknown_keys: Vec::new(),
    }
}

fn field<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str)
}

impl ModuleRuntime {
    async fn execute(&self, mut args: Value, context: ToolContext) -> Result<ToolResult> {
        let catalog = self.0.catalog.refresh(false).await?;
        let operation = field(&args, "operation").unwrap_or_default().to_owned();
        let offset = args.get("offset").and_then(Value::as_u64);
        if operation == "list" {
            let capability = field(&args, "capability").filter(|wanted| !wanted.is_empty());
            let modules = catalog.modules.values().filter(|module| {
                let offered = &module.package.manifest.capabilities;
                capability.is_none_or(|wanted| offered.iter().any(|known| known == wanted))
            });
            let modules = modules.map(|module| {
                let view = &module.view;
                json!({
                    "name": view.name, "description": view.description,
                    "capabilities": view.capabilities, "enabled": view.enabled,
                })
            });
            let mut answer = page(modules.collect(), offset);
            answer.insert("errors".into(), serde_json::to_value(&catalog.errors)?);
            return listed(&answer);
        }
        if !(self.0.trusted)() {
            return Err(Error::invalid(
                "Accept project trust before activating modules",
            ));
        }
        if operation == "status" {
            return listed(&self.state(Some(&context.session_id)).await?);
        }
        let scope = self.scope(&context.session_id);
        let name = field(&args, "name").unwrap_or_default().to_owned();
        if matches!(operation.as_str(), "activate" | "deactivate") {
            let enabled = operation == "activate";
            let delivery = scope.change(&name, enabled, &context.signal).await?;
            let data = json!({ "kind": "module", "moduleReferences": delivery.references });
            return Ok(ToolResult {
                data: Some(data),
                ..ToolResult::ok(delivery.text)
            });
        }
        let generation = scope.require(&name)?;
        if !catalog
            .modules
            .get(&name)
            .is_some_and(|module| module.view.enabled)
        {
            let text = format!("Module {name} is no longer trusted or enabled");
            return Err(Error::invalid(text));
        }
        match operation.as_str() {
            "call" => {
                let arguments = match args.get_mut("arguments").map(Value::take) {
                    Some(Value::Object(arguments)) => arguments,
                    _ => JsonObject::new(),
                };
                let tool = field(&args, "tool").unwrap_or_default();
                generation.call(tool, arguments, context).await
            }
            "tools" => {
                let tools = generation.tools();
                listed(&page(
                    tools.iter().map(|tool| tool_view(&**tool)).collect(),
                    offset,
                ))
            }
            _ => {
                let resource = field(&args, "resource").unwrap_or_default();
                Ok(read_page(
                    generation.resource(resource)?,
                    &name,
                    resource,
                    offset,
                ))
            }
        }
    }
}

/// One page of a list, with the offset of the next one if there is more.
fn page(items: Vec<Value>, offset: Option<u64>) -> JsonObject {
    let start = usize::try_from(offset.unwrap_or(0)).unwrap_or(usize::MAX);
    let end = start.saturating_add(PAGE_SIZE);
    let more = end < items.len();
    let items: Vec<Value> = items.into_iter().skip(start).take(PAGE_SIZE).collect();
    let mut page = JsonObject::new();
    page.insert("items".into(), items.into());
    if more {
        page.insert("nextOffset".into(), end.into());
    }
    page
}

pub(crate) fn tool_view(tool: &dyn Tool) -> Value {
    let spec = tool.spec();
    json!({
        "name": spec.name, "description": spec.description, "parameters": spec.parameters,
    })
}

/// `value` as a result the model reads as data of the modules.
pub(crate) fn listed<T: Serialize>(value: &T) -> Result<ToolResult> {
    let text = json::stringify_pretty(&serde_json::to_value(value)?);
    Ok(ToolResult {
        provenance: Some(Provenance {
            source: UntrustedSource::Mcp,
            reference: Some("module catalog".into()),
        }),
        ..ToolResult::ok(format!("```json\n{text}\n```"))
    })
}

/// A part of a guide, starting at `offset` UTF-16 units.
pub(crate) fn read_page(
    text: &str,
    module: &str,
    resource: &str,
    offset: Option<u64>,
) -> ToolResult {
    let length = utf16::len(text);
    let start = usize::try_from(offset.unwrap_or(0)).unwrap_or(usize::MAX);
    let end = start.saturating_add(READ_UNITS).min(length);
    let fields = [
        ("Module", Some(module.to_owned())),
        ("Resource", Some(resource.to_owned())),
        ("Offset", Some(start.to_string())),
        ("Next offset", (end < length).then(|| end.to_string())),
    ];
    let part = if start < end {
        utf16::slice(text, start, end)
    } else {
        ""
    };
    ToolResult {
        provenance: Some(Provenance {
            source: UntrustedSource::File,
            reference: Some(format!("module:{module}/{resource}")),
        }),
        ..ToolResult::ok(markdown_data("Module resource", &fields, part))
    }
}
