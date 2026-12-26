//! A tool the model can call.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::json::{JsonObject, SharedObject};
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_events::event::RunRole;
use fl_events::provider::ToolSchema;
use fl_events::tool::Provenance;
use fl_proto::str_enum;
use serde::Deserialize;
use serde_json::Value;

use crate::ToolContext;

/// The name of the tool that loads waiting tools.
pub const TOOL_SEARCH: &str = "tool_search";

str_enum!(ToolSource { Builtin = "builtin", Mcp = "mcp", Skill = "skill", Module = "module" });

/// Which models find the tool only through `tool_search`. The order is that of `forModel`: a
/// registry for `Common` also leaves `Rare` tools waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolLoading {
    /// Waits for every model.
    Rare,
    /// Waits for frontier models and small context windows.
    Common,
    /// Waits for small windows only.
    Large,
}

/// What does not change between calls. `schemas/tools/<name>.json` holds it in this shape.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON schema with an object at its root, as providers get it.
    pub parameters: SharedObject,
    #[serde(default = "builtin")]
    pub source: ToolSource,
    /// Whether a call can change something. Such calls run one at a time, are not retried, and
    /// truncated arguments of theirs are refused.
    #[serde(default)]
    pub mutating: bool,
    /// Heading the tool stands under while it waits behind `tool_search`, such as `worktree`.
    #[serde(default)]
    pub group: Option<String>,
    /// `None` is never left waiting, except for MCP tools, which wait like `Rare`.
    #[serde(default)]
    pub loading: Option<ToolLoading>,
    /// The tool that loads this one. Until then it waits, and `tool_search` does not offer it.
    #[serde(default)]
    pub opens_with: Option<String>,
    /// Agents of a Talker and Worker chat that get the tool.
    #[serde(default = "worker_only")]
    pub roles: Vec<RunRole>,
    /// Runs Flecten itself; never handed to subagents.
    #[serde(default)]
    pub app: bool,
    /// Host descriptor of a revision-trusted module manifest, never an MCP annotation.
    #[serde(default)]
    pub trusted_read_only: bool,
    /// What an MCP server says of its own tool. It opens a tool while planning and grants nothing.
    #[serde(default)]
    pub read_only_hint: bool,
}

fn builtin() -> ToolSource {
    ToolSource::Builtin
}

fn worker_only() -> Vec<RunRole> {
    vec![RunRole::Worker]
}

impl ToolSpec {
    /// Reads a file of `schemas/tools`: `ToolSpec::parse(&fl_base::schema!("tools/read.json"))`.
    /// Every chat has tools of its own, but one copy of each file is enough for all.
    pub fn parse(text: &str) -> Result<Self> {
        static PARSED: Mutex<BTreeMap<[u8; 32], ToolSpec>> = Mutex::new(BTreeMap::new());
        let key = fl_base::hash::sha256(text.as_bytes());
        let mut parsed = PARSED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(spec) = parsed.get(&key) {
            return Ok(spec.clone());
        }
        let spec: Self = fl_base::json::parse_as(text)?;
        parsed.insert(key, spec.clone());
        Ok(spec)
    }

    /// A built-in tool that changes nothing, for schemas made at run time.
    pub fn new(name: &str, description: &str, parameters: JsonObject) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            parameters: parameters.into(),
            source: ToolSource::Builtin,
            mutating: false,
            group: None,
            loading: None,
            opens_with: None,
            roles: worker_only(),
            app: false,
            trusted_read_only: false,
            read_only_hint: false,
        }
    }

    /// The part a provider gets.
    pub fn schema(&self) -> ToolSchema {
        ToolSchema {
            name: self.name.clone(),
            description: self.description.clone(),
            parameters: self.parameters.clone(),
            defer_loading: None,
        }
    }
}

/// The action a permission rule sees for a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolPermission {
    /// The tool says nothing: authorization derives the action from its name and arguments.
    Derived,
    /// Runs without a prompt.
    Free,
    Action(PermissionAction),
}

/// An effect the user confirms even where ordinary writes are allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRisk {
    pub label: String,
    pub detail: String,
}

/// A step into the arguments of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgumentStep {
    Key(String),
    Index(usize),
}

/// One thing wrong with the arguments of a call. Repair works on it before the model hears of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgumentIssue {
    /// Empty for the arguments as a whole.
    pub path: Vec<ArgumentStep>,
    pub message: String,
    /// Set when the object at `path` has keys the schema does not know.
    pub unknown_keys: Vec<String>,
}

/// What the registry checks arguments against before `refine`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputSchema<'a> {
    /// `ToolSpec::parameters`.
    Advertised,
    /// A schema that accepts more than the model is told.
    Own(&'a JsonObject),
    /// The far side checks them, as an MCP server does.
    Unchecked,
}

/// A tool. The registry repairs the arguments, checks them against the schema, fills its defaults
/// and calls `refine`; every other method gets the result of that.
pub trait Tool: Send + Sync {
    /// The unchanging part.
    fn spec(&self) -> &ToolSpec;

    /// What the arguments are checked against.
    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Advertised
    }

    /// Checks what the JSON schema cannot say and fills values derived from others.
    fn refine(&self, args: Value) -> Result<Value, Vec<ArgumentIssue>> {
        Ok(args)
    }

    /// The action a permission rule sees. Read only for built-in tools.
    fn permission(&self, _args: &Value) -> ToolPermission {
        ToolPermission::Derived
    }

    /// Read only for built-in tools.
    fn risk(&self, _args: &Value) -> Option<ToolRisk> {
        None
    }

    /// Longest time without progress. `None` or zero: the limit of bash plus 30 seconds.
    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        None
    }

    /// Set for output the outside world wrote; the model sees it as untrusted data.
    fn provenance(&self, _args: &Value) -> Option<Provenance> {
        None
    }

    /// Runs the call. The future owns what it needs: after a timeout a mutation may still finish in
    /// the background, so it watches `context.signal`. An `Err` becomes a failed result.
    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>>;
}

/// The same tool under another description, schema or set of roles.
pub fn with_spec(tool: Arc<dyn Tool>, spec: ToolSpec) -> Arc<dyn Tool> {
    Arc::new(Respecified { tool, spec })
}

struct Respecified {
    tool: Arc<dyn Tool>,
    spec: ToolSpec,
}

impl Tool for Respecified {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        self.tool.input_schema()
    }

    fn refine(&self, args: Value) -> Result<Value, Vec<ArgumentIssue>> {
        self.tool.refine(args)
    }

    fn permission(&self, args: &Value) -> ToolPermission {
        self.tool.permission(args)
    }

    fn risk(&self, args: &Value) -> Option<ToolRisk> {
        self.tool.risk(args)
    }

    fn timeout(&self, args: &Value, context: &ToolContext) -> Option<Duration> {
        self.tool.timeout(args, context)
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        self.tool.provenance(args)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        self.tool.execute(args, context)
    }
}
