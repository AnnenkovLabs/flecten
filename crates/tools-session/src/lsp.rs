//! `lsp`: what a language server knows of a file.

use std::path::Path;
use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result, codes};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{ArgumentIssue, Tool, ToolContext, ToolSpec};
use fl_tool_util::{display_path, resolve_tool_path};
use serde_json::{Value, json};

use crate::input::{at, trim_key};
use crate::lsp_format::{
    format_hover, format_locations, format_symbols, locations, resolve_position, symbols,
};
use crate::util::{self, fail};

const POSITIONAL: [&str; 4] = ["definition", "implementation", "references", "hover"];

pub fn lsp_tool() -> Arc<dyn Tool> {
    Arc::new(Lsp(util::spec(&fl_base::schema!("tools/lsp.json"))))
}

struct Lsp(ToolSpec);

async fn diagnostics(
    file: &Path,
    relative: &str,
    args: &Value,
    context: &ToolContext,
) -> Result<ToolResult> {
    let Some(service) = &context.diagnostics else {
        return Ok(fail("Language server diagnostics service is unavailable."));
    };
    let warnings = util::flag(args, "includeWarnings") != Some(false);
    let Some(items) = service
        .inspect_file(file, warnings, context.signal.clone())
        .await?
    else {
        return Ok(fail(format!(
            "{relative} was not checked: no language server answered and there is no local check for this file."
        )));
    };
    let mut lines = Vec::new();
    let mut found = Vec::new();
    for item in &items {
        let path = display_path(&context.cwd, Path::new(&item.file));
        let severity = item.severity.map_or("error", |severity| severity.as_str());
        let code = item.code.as_deref().filter(|code| !code.is_empty());
        let source = item.source.as_deref().filter(|source| !source.is_empty());
        let tag = code
            .or(source)
            .map_or_else(String::new, |tag| format!(" [{tag}]"));
        lines.push(format!(
            "- [{severity}] line {}:{}{tag}: {}",
            item.line, item.column, item.message
        ));
        let mut entry =
            json!({ "path": path, "line": item.line, "column": item.column, "severity": severity });
        if let Some(code) = code {
            entry["code"] = code.into();
        }
        if let Some(source) = source {
            entry["source"] = source.into();
        }
        entry["message"] = item.message.clone().into();
        found.push(entry);
    }
    let output = if lines.is_empty() {
        format!("No diagnostics in {relative}.")
    } else {
        lines.join("\n")
    };
    Ok(ToolResult {
        data: Some(
            json!({ "kind": "lsp", "op": "diagnostics", "path": relative, "count": found.len(), "diagnostics": found }),
        ),
        ..ToolResult::ok(output)
    })
}

async fn run(args: Value, context: ToolContext) -> Result<ToolResult> {
    if context.signal.is_aborted() {
        return Ok(fail("LSP query aborted"));
    }
    let asked = util::text(&args, "path").unwrap_or_default();
    let file = resolve_tool_path(&context.cwd, asked);
    match tokio::fs::metadata(&file).await {
        Ok(info) if info.is_file() => {}
        Ok(_) => return Ok(fail(format!("{asked} is not a regular file"))),
        Err(_) => return Ok(fail(format!("File not found: {asked}"))),
    }
    let relative = display_path(&context.cwd, &file);
    let op = util::text(&args, "op").unwrap_or_default();
    if op == "diagnostics" {
        return diagnostics(&file, &relative, &args, &context).await;
    }
    let Some(service) = &context.diagnostics else {
        return Ok(fail("Language server diagnostics service is unavailable."));
    };
    let mut line = util::int(&args, "line").unwrap_or(1);
    let mut column = util::int(&args, "column").unwrap_or(1);
    if POSITIONAL.contains(&op) {
        let content = fl_base::strings::lossy(
            tokio::fs::read(&file)
                .await
                .map_err(|error| fl_base::Error::file("read", &file, error))?,
        );
        let resolved = resolve_position(
            &content,
            util::int(&args, "line"),
            util::int(&args, "column"),
            util::text(&args, "symbol"),
        );
        match resolved {
            Ok(position) => (line, column) = position,
            Err(message) => return Ok(fail(message)),
        }
    }
    let uri = url::Url::from_file_path(&file)
        .map_err(|()| fl_base::Error::invalid(format!("Not an absolute path: {asked}")))?;
    let document = json!({ "uri": uri.as_str() });
    let mut params = json!({
        "textDocument": document,
        "position": { "line": line.saturating_sub(1), "character": column.saturating_sub(1) },
    });
    let method = match op {
        "definition" => "textDocument/definition",
        "implementation" => "textDocument/implementation",
        "references" => {
            params["context"] = json!({ "includeDeclaration": true });
            "textDocument/references"
        }
        "hover" => "textDocument/hover",
        "documentSymbol" => {
            params = json!({ "textDocument": document });
            "textDocument/documentSymbol"
        }
        _ => {
            params = json!({ "query": util::text(&args, "query").unwrap_or_default() });
            "workspace/symbol"
        }
    };
    let params: JsonObject = fl_base::json::from_value(params)?;
    let raw = match service
        .query_lsp(&file, method, params, context.signal.clone())
        .await
    {
        Ok(raw) => raw,
        Err(error) if error.code == codes::NOT_FOUND => {
            return Ok(fail(format!(
                "No language server answered for {relative}. It may not be installed or may not support this operation; fall back to grep."
            )));
        }
        Err(error) => return Err(error),
    };
    let (output, data) = match op {
        "hover" => {
            let hover = format_hover(&raw);
            let data = json!({ "kind": "lsp", "op": op, "path": relative, "line": line, "column": column, "hover": hover });
            (hover, data)
        }
        "documentSymbol" | "workspaceSymbol" => {
            let found = symbols(&context.cwd, &raw);
            let data = json!({ "kind": "lsp", "op": op, "path": relative, "count": found.len(), "symbols": found });
            (format_symbols(&found), data)
        }
        _ => {
            let total = match &raw {
                Value::Array(items) => items.len(),
                Value::Object(_) => 1,
                _ => 0,
            };
            let found = locations(&context.cwd, &raw);
            let data = json!({ "kind": "lsp", "op": op, "path": relative, "line": line, "column": column, "count": found.len(), "locations": found });
            (format_locations(&found, total), data)
        }
    };
    Ok(ToolResult {
        data: Some(data),
        ..ToolResult::ok(output)
    })
}

impl Tool for Lsp {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn refine(&self, mut args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        trim_key(&mut args, "symbol");
        if util::text(&args, "symbol") == Some("") {
            return Err(vec![at(
                "symbol",
                "Too short: expected at least 1 characters",
            )]);
        }
        let positional = util::text(&args, "op").is_some_and(|op| POSITIONAL.contains(&op));
        if positional && args.get("line").is_none() && args.get("symbol").is_none() {
            return Err(vec![at(
                "line",
                "Provide a 1-based line or a symbol for this operation.",
            )]);
        }
        Ok(args)
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        Some(Provenance {
            source: UntrustedSource::File,
            reference: util::text(args, "path").map(str::to_owned),
        })
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(run(args, context))
    }
}
