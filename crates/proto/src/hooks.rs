//! Hook definitions, samples and run reports.

use indexmap::IndexMap;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::check::{
    ensure, join, len, number, opt_len, opt_number, opt_trimmed, range, trimmed, url,
};
pub use crate::hooks_config::HooksConfig;
pub use crate::hooks_events::{HookEventInfo, HookName, hook_can_block};
use crate::{Issue, Validate, parsed, str_enum};

pub const MAX_HOOKS_PER_EVENT: usize = 64;

str_enum!(HookMatcherField {
    Tool = "tool", Path = "path", PathPrefix = "pathPrefix", Command = "command",
    CommandPrefix = "commandPrefix",
});

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HookMatcherFields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_prefix: Option<String>,
}

/// A tool name pattern ("*" by default) or conditions on the call.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum HookMatcher {
    Pattern(String),
    Fields(HookMatcherFields),
}

impl Default for HookMatcher {
    fn default() -> Self {
        HookMatcher::Pattern("*".to_owned())
    }
}

impl<'de> Deserialize<'de> for HookMatcher {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(pattern) => Ok(HookMatcher::Pattern(pattern)),
            value @ Value::Object(_) => HookMatcherFields::deserialize(value)
                .map(HookMatcher::Fields)
                .map_err(D::Error::custom),
            _ => Err(D::Error::custom("matcher: expected a string or an object")),
        }
    }
}

str_enum!(HookResponseFormat { Json = "json", Text = "text" });
str_enum!(
    #[derive(Default)]
    HookKind { #[default] Command = "command", Http = "http" }
);

fn default_timeout() -> u64 {
    10_000
}

fn default_true() -> bool {
    true
}

/// One configured hook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookConfiguration {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<HookResponseFormat>,
    #[serde(rename = "type", default)]
    pub kind: HookKind,
    #[serde(default)]
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_allowlist: Option<Vec<String>>,
    #[serde(default)]
    pub matcher: HookMatcher,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(rename = "async", default)]
    pub is_async: bool,
    #[serde(default)]
    pub fail_closed: bool,
}

str_enum!(HookPermissionAction {
    Read = "read", Write = "write", Shell = "shell", Network = "network", Mcp = "mcp",
    Skill = "skill", ExternalPath = "external_path",
});

/// Made-up input for testing hooks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HookSample {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_action: Option<HookPermissionAction>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum HookSource {
    Project,
    Module { name: String, revision: String },
}

str_enum!(HookDecision { Allow = "allow", Deny = "deny" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookRun {
    pub event: HookName,
    pub index: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<HookSource>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<HookDecision>,
    #[serde(serialize_with = "number")]
    pub duration_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(rename = "async", skip_serializing_if = "Option::is_none")]
    pub is_async: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_number")]
    pub exit_code: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timed_out: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aborted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_truncated: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookTestResult {
    pub matched: bool,
    pub blocked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub context: Vec<String>,
    pub runs: Vec<HookRun>,
}

impl Validate for HookMatcher {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            HookMatcher::Pattern(pattern) => trimmed(pattern, 0, 128, path, ""),
            HookMatcher::Fields(fields) => {
                opt_trimmed(&mut fields.tool, 1, 128, path, "tool")?;
                opt_len(&fields.path, 1, 4096, path, "path")?;
                opt_len(&fields.path_prefix, 1, 4096, path, "pathPrefix")?;
                opt_len(&fields.command, 1, 8192, path, "command")?;
                opt_trimmed(&mut fields.command_prefix, 1, 8192, path, "commandPrefix")
            }
        }
    }
}

impl Validate for HookConfiguration {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.id, 1, 128, path, "id")?;
        opt_trimmed(&mut self.name, 0, 120, path, "name")?;
        trimmed(&mut self.command, 0, 8192, path, "command")?;
        let protocol = match &mut self.url {
            Some(address) => Some(url(address, path, "url")?.scheme().to_owned()),
            None => None,
        };
        for name in self.env_allowlist.iter().flatten() {
            len(name, 1, usize::MAX, path, "envAllowlist")?;
        }
        if let Some(names) = &self.env_allowlist {
            crate::check::count(names.len(), 0, 64, path, "envAllowlist")?;
        }
        self.matcher.validate(&join(path, "matcher"))?;
        range(self.timeout_ms as f64, 100.0, 60_000.0, path, "timeoutMs")?;
        match self.kind {
            HookKind::Http => {
                let web = matches!(protocol.as_deref(), Some("http" | "https"));
                ensure(web, path, "url", "HTTP hook needs an http or https URL")
            }
            HookKind::Command => ensure(
                !self.command.is_empty(),
                path,
                "command",
                "Hook command is required",
            ),
        }
    }
}

impl Validate for HookSample {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.tool_name, 1, 128, path, "toolName")?;
        opt_len(&self.path, 0, 4096, path, "path")?;
        opt_len(&self.command, 0, 8192, path, "command")?;
        opt_len(&self.prompt, 0, 16_000, path, "prompt")
    }
}

impl Validate for HookRun {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        range(self.duration_ms, 0.0, f64::MAX, path, "durationMs")
    }
}

impl Validate for HookTestResult {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.runs.validate(&join(path, "runs"))
    }
}

parsed!(HookConfiguration, HookSample, HookRun, HookTestResult);
