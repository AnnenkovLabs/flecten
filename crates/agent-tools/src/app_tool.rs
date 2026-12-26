//! One tool of this crate: its schema file and the functions that answer for it.

use std::borrow::Cow;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{
    ArgumentIssue, ArgumentStep, Tool, ToolContext, ToolPermission, ToolRisk, ToolSpec,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::host::AgentHost;

type Run = dyn Fn(Value, ToolContext) -> BoxFuture<'static, Result<ToolResult>> + Send + Sync;
type Risk = dyn Fn(&Value) -> Option<ToolRisk> + Send + Sync;

/// A tool with the answers that rarely differ already filled in.
pub(crate) struct AppTool {
    spec: ToolSpec,
    permission: ToolPermission,
    risk: Option<Box<Risk>>,
    timeout: Option<Duration>,
    provenance: Option<(UntrustedSource, &'static str)>,
    /// Text fields that are trimmed and have to say something afterwards.
    trimmed: &'static [&'static str],
    one_line: Option<&'static str>,
    run: Box<Run>,
}

/// The tool of `schema`, whose `run` gets the host, the typed arguments and the context.
pub(crate) fn tool<A, F, Fut>(
    host: &Arc<AgentHost>,
    schema: Cow<'static, str>,
    run: F,
) -> Result<AppTool>
where
    A: DeserializeOwned + Send + 'static,
    F: Fn(Arc<AgentHost>, A, ToolContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<ToolResult>> + Send + 'static,
{
    let host = host.clone();
    let run =
        Box::new(
            move |args: Value, context: ToolContext| match fl_base::json::read::<A>(args) {
                Ok(args) => Box::pin(run(host.clone(), args, context)) as BoxFuture<'static, _>,
                Err(issue) => Box::pin(async move { Err(issue.into()) }),
            },
        );
    Ok(AppTool {
        spec: ToolSpec::parse(&schema)?,
        permission: ToolPermission::Free,
        risk: None,
        timeout: None,
        provenance: None,
        trimmed: &[],
        one_line: None,
        run,
    })
}

impl AppTool {
    /// The action a permission rule sees; without it the call runs unasked.
    pub(crate) fn needs(mut self, action: PermissionAction) -> Self {
        self.permission = ToolPermission::Action(action);
        self
    }

    pub(crate) fn reads(self) -> Self {
        self.needs(PermissionAction::Read)
    }

    pub(crate) fn writes(self) -> Self {
        self.needs(PermissionAction::Write)
    }

    pub(crate) fn risky(
        mut self,
        risk: impl Fn(&Value) -> Option<ToolRisk> + Send + Sync + 'static,
    ) -> Self {
        self.risk = Some(Box::new(risk));
        self
    }

    pub(crate) fn limit(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub(crate) fn from(mut self, source: UntrustedSource, reference: &'static str) -> Self {
        self.provenance = Some((source, reference));
        self
    }

    pub(crate) fn trim(mut self, fields: &'static [&'static str]) -> Self {
        self.trimmed = fields;
        self
    }

    pub(crate) fn single_line(mut self, field: &'static str) -> Self {
        self.one_line = Some(field);
        self
    }

    pub(crate) fn shared(self) -> Arc<dyn Tool> {
        Arc::new(self)
    }
}

fn issue(field: &str, message: &str) -> ArgumentIssue {
    ArgumentIssue {
        path: vec![ArgumentStep::Key(field.to_owned())],
        message: message.to_owned(),
        unknown_keys: Vec::new(),
    }
}

impl Tool for AppTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, mut args: Value) -> Result<Value, Vec<ArgumentIssue>> {
        let mut issues = Vec::new();
        for field in self.trimmed {
            if let Some(Value::String(text)) = args.get_mut(*field) {
                *text = fl_base::strings::trim(text).to_owned();
                if text.is_empty() {
                    issues.push(issue(field, "Write something here; spaces do not count."));
                }
            }
        }
        if let Some(field) = self.one_line
            && let Some(text) = args.get(field).and_then(Value::as_str)
            && text.contains(['\n', '\r'])
        {
            issues.push(issue(field, "Write one line."));
        }
        if issues.is_empty() {
            Ok(args)
        } else {
            Err(issues)
        }
    }

    fn permission(&self, _args: &Value) -> ToolPermission {
        self.permission
    }

    fn risk(&self, args: &Value) -> Option<ToolRisk> {
        self.risk.as_ref().and_then(|risk| risk(args))
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        self.timeout
    }

    fn provenance(&self, _args: &Value) -> Option<Provenance> {
        self.provenance.map(|(source, reference)| Provenance {
            source,
            reference: Some(reference.to_owned()),
        })
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        (self.run)(args, context)
    }
}

/// A successful result.
pub(crate) fn ok(output: impl Into<String>) -> Result<ToolResult> {
    Ok(ToolResult::ok(output.into()))
}

/// A failed result the model reads.
pub(crate) fn fail(error: impl Into<String>) -> Result<ToolResult> {
    Ok(ToolResult {
        ok: false,
        error: Some(error.into()),
        ..ToolResult::default()
    })
}

/// A successful result with data for the interface.
pub(crate) fn shown(output: impl Into<String>, data: Value) -> Result<ToolResult> {
    Ok(ToolResult {
        data: Some(data),
        ..ToolResult::ok(output.into())
    })
}

/// A string argument as `risk` sees it.
pub(crate) fn text<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or_default()
}
