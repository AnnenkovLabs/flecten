//! Which tools a run offers its model.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use fl_events::approval::PermissionAction;
use fl_events::prompt_stamp::HarnessArchetype;
use fl_ports::{
    FileDiagnostics, PermissionEngine, SandboxPolicy, SessionOptions, Tool, ToolRegistry,
    ToolSource, ToolSpec, with_spec,
};
use serde_json::Value;

use crate::model_profile::{EditFormat, compile_model_profile, tools_wait_up_to};

const NETWORK_TOOLS: [&str; 3] = ["web_fetch", "web_search", "generate_image"];
/// `bash` does their work; they stay for old conversations.
const MERGED_TOOLS: [&str; 2] = ["terminal", "jobs"];
const BENCHMARK_HIDDEN: [&str; 10] = [
    "ask",
    "memory",
    "skill",
    "module",
    "web_fetch",
    "web_search",
    "generate_image",
    "browser_open",
    "task",
    "lsp",
];
const HASHLINE_HINT: &str = " In hashline mode read prints each line as LINE:HH|text. Prefer hashEdits with LINE:HH anchors copied from the latest read: replace or delete start..end, or insert_after start. For .py files prefer standard oldString/newString edits.";

/// The browser is on the network even when it shows a page of this computer.
fn is_browser(tool: &ToolSpec) -> bool {
    tool.source == ToolSource::Builtin && tool.group.as_deref() == Some("browser")
}

fn needs_network(tool: &ToolSpec) -> bool {
    NETWORK_TOOLS.contains(&tool.name.as_str()) || is_browser(tool)
}

/// What decides beside the model whether a tool is offered.
#[derive(Clone, Default)]
pub struct ToolConditions<'a> {
    pub cwd: Option<&'a Path>,
    /// The user can answer questions.
    pub questions: bool,
    /// A language server is there.
    pub diagnostics: bool,
    /// Nobody sits in front of the run.
    pub headless: bool,
    pub benchmark: bool,
    pub modules: bool,
    pub skills: bool,
    pub permissions: Option<&'a dyn PermissionEngine>,
    pub sandbox: Option<&'a dyn SandboxPolicy>,
}

fn actions_of(tool: &dyn Tool) -> &'static [PermissionAction] {
    use PermissionAction as Action;
    match tool.spec().source {
        ToolSource::Mcp => return &[],
        ToolSource::Skill => return &[Action::Skill],
        _ => {}
    }
    if is_browser(tool.spec()) {
        return &[Action::Network];
    }
    match tool.spec().name.as_str() {
        "generate_image" => &[Action::Write],
        "web_fetch" | "web_search" => &[Action::Network],
        "bash" | "batch_exec" => &[Action::Shell],
        "terminal" | "jobs" => &[Action::Shell, Action::Read],
        "write" | "edit" | "apply_patch" | "notebook_edit" => &[Action::Write],
        "read" | "media_read" | "grep" | "glob" | "lsp" => &[Action::Read],
        _ => &[],
    }
}

/// Tools that cannot work now or do not fit the model. They leave the request and stay known for
/// old conversations and for checks of rights.
pub fn hidden_tool_specs(
    tools: &dyn ToolRegistry,
    model: &str,
    provider: Option<&str>,
    conditions: &ToolConditions<'_>,
) -> HashSet<String> {
    let profile = compile_model_profile(model, provider);
    // A run ends with a closing summary; `done` would be a second way.
    let mut hidden: Vec<&str> = vec!["done"];
    hidden.extend(MERGED_TOOLS);
    let has = |name: &str| tools.get(name).is_some();
    if profile.edit_format == EditFormat::ApplyPatch {
        if has("apply_patch") {
            hidden.push("edit");
            if !profile.keep_write_with_patch {
                hidden.push("write");
            }
        }
    } else if has("edit") || has("write") {
        hidden.push("apply_patch");
    }
    if !conditions.questions || conditions.headless {
        hidden.push("ask");
    }
    if !conditions.diagnostics {
        hidden.push("lsp");
    }
    if conditions.headless && !conditions.modules {
        hidden.push("module");
    }
    if conditions.headless && !conditions.skills {
        hidden.push("skill");
    }
    if conditions.benchmark {
        hidden.extend(BENCHMARK_HIDDEN);
        let extra: &[&str] = match profile.archetype {
            HarnessArchetype::FrontierMinimal => &["todo", "grep", "glob"],
            HarnessArchetype::StructuredOpen => &["todo"],
            HarnessArchetype::GuidedSmall => &["batch_exec"],
        };
        hidden.extend(extra);
    }
    let mut hidden: HashSet<String> = hidden.into_iter().map(str::to_owned).collect();
    let offline = conditions
        .sandbox
        .is_some_and(|sandbox| !sandbox.allow_network());
    let cwd = conditions
        .cwd
        .map(Path::to_string_lossy)
        .unwrap_or_default();
    for tool in tools.list() {
        let name = &tool.spec().name;
        let actions = actions_of(&*tool);
        let denied = !actions.is_empty()
            && conditions.permissions.is_some_and(|permissions| {
                actions
                    .iter()
                    .all(|action| permissions.is_unconditionally_denied(*action, name, &cwd))
            });
        if denied || (offline && needs_network(tool.spec())) {
            hidden.insert(name.clone());
        }
    }
    hidden
}

/// The same tool without one argument.
fn without_argument(tool: &Arc<dyn Tool>, name: &str) -> Option<Arc<dyn Tool>> {
    let mut spec = tool.spec().clone();
    let properties = spec.parameters.get_mut("properties")?.as_object_mut()?;
    properties.shift_remove(name)?;
    if let Some(Value::Array(required)) = spec.parameters.get_mut("required") {
        required.retain(|key| key.as_str() != Some(name));
    }
    Some(with_spec(tool.clone(), spec))
}

/// `edit` as models that edit by line hashes get it. The tool itself announces the shorter form.
fn hashline_edit() -> &'static ToolSpec {
    static SPEC: LazyLock<ToolSpec> = LazyLock::new(|| {
        ToolSpec::parse(&fl_base::schema!("tools/edit.hashline.json")).expect("the schema of edit")
    });
    &SPEC
}

/// The definitions that depend on the run: line hashes only for models that edit by them, memory
/// only where there is one.
fn reshape(tool: &Arc<dyn Tool>, hashline: bool, memory: bool) -> Option<Arc<dyn Tool>> {
    match tool.spec().name.as_str() {
        "edit" if hashline => {
            let mut spec = tool.spec().clone();
            spec.parameters = hashline_edit().parameters.clone();
            spec.description.push_str(HASHLINE_HINT);
            Some(with_spec(tool.clone(), spec))
        }
        "edit" => without_argument(tool, "hashEdits"),
        "done" if !memory => without_argument(tool, "memoryCandidates"),
        _ => None,
    }
}

/// The tools of a run. Which ones wait follows its model, so a switch counts from the next run.
pub fn run_tools(
    options: &SessionOptions,
    has_memory: bool,
    conditions: &ToolConditions<'_>,
) -> Arc<dyn ToolRegistry> {
    let provider = Some(options.provider_id.as_str());
    let hashline =
        compile_model_profile(&options.model, provider).edit_format == EditFormat::Hashline;
    let tools = if has_memory {
        options.tools.clone()
    } else {
        options
            .tools
            .clone()
            .without(&HashSet::from(["memory".to_owned()]))
    };
    let tools = tools
        .reshape(&|tool| reshape(tool, hashline, has_memory))
        .for_model(tools_wait_up_to(
            &options.model,
            provider,
            Some(options.context.window),
        ));
    let hidden = hidden_tool_specs(&*tools, &options.model, provider, conditions);
    tools.hide_specs(&hidden)
}

/// The tools of a session's next run, as its options and the environment say. A click in a summary
/// starts a run without any.
pub(crate) fn session_tools(
    options: &SessionOptions,
    diagnostics: &dyn FileDiagnostics,
    has_memory: bool,
    summary_wake: bool,
) -> Arc<dyn ToolRegistry> {
    if summary_wake {
        let all = options.tools.list();
        let names = all.iter().map(|tool| tool.spec().name.clone()).collect();
        return options.tools.clone().without(&names);
    }
    let conditions = ToolConditions {
        cwd: Some(&options.cwd),
        questions: options
            .approval_timeout
            .is_none_or(|timeout| !timeout.is_zero()),
        diagnostics: diagnostics.has_language_server(),
        headless: std::env::var("FLECTEN_CLI_HEADLESS").is_ok_and(|value| value == "1"),
        benchmark: is_benchmark(),
        modules: options
            .modules
            .as_ref()
            .is_some_and(|modules| modules.has_modules()),
        skills: options.tools.get("skill").is_some(),
        permissions: options.permissions.as_deref(),
        sandbox: options.boundary.sandbox.as_deref(),
    };
    run_tools(options, has_memory, &conditions)
}

/// Whether the program is being measured.
pub(crate) fn is_benchmark() -> bool {
    std::env::var("FLECTEN_BENCHMARK").is_ok_and(|value| value == "1")
}
