//! The tools of a session: what the model is sent, and how a call is checked.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::BoxFuture;
use fl_base::json::JsonObject;
use fl_events::provider::ToolSchema;
use fl_events::{Message, ToolCall, ToolResult};
use fl_ports::{
    ArgumentIssue, InputSchema, PreparedCall, RegistryMaker, ReshapeTool, Tool, ToolContext,
    ToolLimits, ToolLoading, ToolRegistry, ToolSource, ToolSpec, with_spec,
};
use fl_tool_util::{repair_tool_input, resolve_tool_alias};
use serde_json::{Value, json};

use crate::input;
use crate::run;
use crate::tool_search::{self, Loaded, TOOL_SEARCH, ToolSearch};
use crate::util::fail;

/// Why a tool may not be used in this registry; `None` allows it.
pub type AuthorizeInRegistry =
    Arc<dyn Fn(&Arc<dyn Tool>, &ToolContext) -> Option<String> + Send + Sync>;

#[derive(Clone)]
pub struct RegistryOptions {
    pub limits: ToolLimits,
    /// MCP and `rare` tools wait behind `tool_search` in this registry.
    pub deferred: bool,
    /// The last loading level that waits for this model.
    pub waits_up_to: ToolLoading,
    /// Tools omitted from provider schemas while remaining resolvable for policy checks.
    pub hidden: HashSet<String>,
    pub authorize: Option<AuthorizeInRegistry>,
    /// Descriptions sent in place of the current ones, by tool name.
    pub texts: BTreeMap<String, String>,
}

impl RegistryOptions {
    /// Every tool ready from the start.
    pub fn new(limits: ToolLimits) -> Self {
        Self {
            limits,
            deferred: false,
            waits_up_to: ToolLoading::Rare,
            hidden: HashSet::new(),
            authorize: None,
            texts: BTreeMap::new(),
        }
    }
}

/// The implementation of [`ToolRegistry`].
pub struct Registry {
    /// In the order of registration, `tool_search` last.
    tools: Vec<Arc<dyn Tool>>,
    options: RegistryOptions,
    limits: Mutex<ToolLimits>,
    loaded: Loaded,
}

/// A registry in which every tool is ready from the start.
pub fn registry_maker() -> RegistryMaker {
    Arc::new(|tools, limits, authorize| {
        let mut options = RegistryOptions::new(limits);
        options.authorize = Some(Arc::new(move |tool, context| {
            authorize(&tool.spec().name, context)
        }));
        Registry::new(tools, options)
    })
}

fn invalid_args(error: impl Into<String>) -> ToolResult {
    ToolResult {
        data: Some(json!({ "errorKind": "invalid_args" })),
        ..fail(error)
    }
}

/// What the arguments must pass: the schema with its defaults, then what the tool adds.
fn checked(tool: &dyn Tool, args: &Value) -> Result<Value, Vec<ArgumentIssue>> {
    let schema = match tool.input_schema() {
        InputSchema::Advertised => Some(&*tool.spec().parameters),
        InputSchema::Own(schema) => Some(schema),
        InputSchema::Unchecked => None,
    };
    let mut args = args.clone();
    if let Some(schema) = schema {
        let issues = input::check(schema, &args);
        if !issues.is_empty() {
            return Err(issues);
        }
        input::fill_defaults(&Value::Object(schema.clone()), &mut args);
    }
    fl_base::json::whole_numbers(&mut args);
    tool.refine(args)
}

impl Registry {
    /// A second tool of a name already taken is left out.
    pub fn new(tools: Vec<Arc<dyn Tool>>, options: RegistryOptions) -> Arc<Self> {
        let loaded = Loaded::default();
        let mut kept: Vec<Arc<dyn Tool>> = Vec::with_capacity(tools.len() + 1);
        let mut names = HashSet::new();
        for tool in tools {
            // Each registry makes its own, listing what waits in it.
            let name = &tool.spec().name;
            if name != TOOL_SEARCH && names.insert(name.clone()) {
                kept.push(worded(tool, &options.texts));
            }
        }
        let limits = Mutex::new(options.limits);
        let mut registry = Self {
            tools: kept,
            options,
            limits,
            loaded,
        };
        let shown = |tool: &&Arc<dyn Tool>| !registry.options.hidden.contains(&tool.spec().name);
        let (waiting, ready): (Vec<_>, Vec<_>) = registry
            .tools
            .iter()
            .filter(shown)
            .cloned()
            .partition(|tool| registry.waits_spec(tool.spec()));
        // What another tool opens is loaded by that tool, so it is not offered here.
        let waiting: Vec<_> = waiting
            .into_iter()
            .filter(|tool| tool.spec().opens_with.is_none())
            .collect();
        if !waiting.is_empty() {
            let ready = ready.iter().map(|tool| tool.spec().name.clone()).collect();
            let search = ToolSearch::new(waiting, ready, Arc::clone(&registry.loaded));
            let search = worded(Arc::new(search), &registry.options.texts);
            registry.tools.push(search);
        }
        Arc::new(registry)
    }

    fn waits_spec(&self, spec: &ToolSpec) -> bool {
        if let Some(opener) = &spec.opens_with {
            return self.tools.iter().any(|tool| tool.spec().name == *opener);
        }
        self.options.deferred && tool_search::waits_for(spec, self.options.waits_up_to)
    }

    fn derive(&self, tools: Vec<Arc<dyn Tool>>, mut options: RegistryOptions) -> Arc<Self> {
        options.limits = *self.limits.lock().unwrap_or_else(PoisonError::into_inner);
        let scoped = Self::new(tools, options);
        scoped.load(&self.loaded_tools());
        scoped
    }

    fn is_hidden(&self, name: &str) -> bool {
        self.options.hidden.contains(name)
    }

    fn schemas<'a>(tools: impl Iterator<Item = &'a Arc<dyn Tool>>) -> Vec<ToolSchema> {
        tools.map(|tool| tool.spec().schema()).collect()
    }
}

fn worded(tool: Arc<dyn Tool>, texts: &BTreeMap<String, String>) -> Arc<dyn Tool> {
    let spec = tool.spec();
    match texts.get(&spec.name) {
        Some(text) if *text != spec.description => {
            let mut spec = spec.clone();
            spec.description = text.clone();
            with_spec(tool, spec)
        }
        _ => tool,
    }
}

impl ToolRegistry for Registry {
    fn for_session(self: Arc<Self>, messages: &[Message]) -> Arc<dyn ToolRegistry> {
        let opens = |tool: &Arc<dyn Tool>| tool.spec().opens_with.is_some();
        if !self.options.deferred && !self.tools.iter().any(opens) {
            return self;
        }
        let scoped = self.derive(self.list(), self.options.clone());
        scoped
            .loaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        scoped.load(&tool_search::restored_tool_loads(messages));
        scoped
    }

    fn for_model(self: Arc<Self>, waits_up_to: ToolLoading) -> Arc<dyn ToolRegistry> {
        if !self.options.deferred || waits_up_to == self.options.waits_up_to {
            return self;
        }
        let mut options = self.options.clone();
        options.waits_up_to = waits_up_to;
        self.derive(self.list(), options)
    }

    fn keep_texts(self: Arc<Self>, texts: &BTreeMap<String, String>) -> Arc<dyn ToolRegistry> {
        let same = texts.iter().all(|(name, text)| {
            self.get(name)
                .is_none_or(|tool| tool.spec().description == *text)
        });
        if same {
            return self;
        }
        let mut options = self.options.clone();
        options.texts = texts.clone();
        self.derive(self.list(), options)
    }

    fn hide_specs(self: Arc<Self>, names: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        let added: Vec<&String> = names
            .iter()
            .filter(|name| self.get(name).is_some() && !self.is_hidden(name))
            .collect();
        if added.is_empty() {
            return self;
        }
        let mut options = self.options.clone();
        options.hidden.extend(added.into_iter().cloned());
        self.derive(self.list(), options)
    }

    fn reshape(self: Arc<Self>, transform: ReshapeTool<'_>) -> Arc<dyn ToolRegistry> {
        let mut changed = false;
        let tools = self
            .tools
            .iter()
            .map(|tool| match transform(tool) {
                Some(next) => {
                    changed = true;
                    next
                }
                None => Arc::clone(tool),
            })
            .collect();
        if !changed {
            return self;
        }
        self.derive(tools, self.options.clone())
    }

    fn without(self: Arc<Self>, names: &HashSet<String>) -> Arc<dyn ToolRegistry> {
        if !names.iter().any(|name| self.get(name).is_some()) {
            return self;
        }
        let tools = self
            .tools
            .iter()
            .filter(|tool| !names.contains(&tool.spec().name))
            .cloned()
            .collect();
        let mut options = self.options.clone();
        options.hidden.retain(|name| !names.contains(name));
        self.derive(tools, options)
    }

    fn waits_up_to(&self) -> Option<ToolLoading> {
        self.options.deferred.then_some(self.options.waits_up_to)
    }

    fn set_limits(&self, limits: ToolLimits) {
        *self.limits.lock().unwrap_or_else(PoisonError::into_inner) = limits;
    }

    fn waits(&self, name: &str) -> bool {
        self.get(name)
            .is_some_and(|tool| self.waits_spec(tool.spec()))
    }

    fn unloaded(&self, name: &str) -> bool {
        self.waits(name)
            && !self.is_hidden(name)
            && !self.loaded_tools().iter().any(|loaded| loaded == name)
    }

    fn loaded_tools(&self) -> Vec<String> {
        self.loaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn load(&self, names: &[String]) {
        let known: Vec<String> = names
            .iter()
            .filter(|name| self.get(name).is_some())
            .cloned()
            .collect();
        tool_search::load_tools(&self.loaded, &known);
    }

    fn load_refused(&self, result: &ToolResult) {
        if let Some(names) = tool_search::loads_of(result) {
            self.load(&names);
        }
    }

    fn load_opened(&self, name: &str, result: &ToolResult) {
        if result.ok && self.source(&self.canonical_name(name)) == ToolSource::Builtin {
            self.load_refused(result);
        }
    }

    fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools
            .iter()
            .find(|tool| tool.spec().name == name)
            .cloned()
    }

    fn list(&self) -> Vec<Arc<dyn Tool>> {
        self.tools.clone()
    }

    fn canonical_name(&self, name: &str) -> String {
        resolve_tool_alias(name, &|known| self.get(known).is_some()).to_owned()
    }

    fn authorize(&self, name: &str, context: &ToolContext) -> Option<String> {
        // Loading grants nothing, and a wrapping registry may wait on tools this one does not.
        if name == TOOL_SEARCH {
            return None;
        }
        match self.get(&self.canonical_name(name)) {
            Some(tool) => self
                .options
                .authorize
                .as_ref()
                .and_then(|authorize| authorize(&tool, context)),
            None => Some(format!("Unknown tool: {name}")),
        }
    }

    fn specs(&self) -> Vec<ToolSchema> {
        let mut specs = self.static_specs();
        for name in self.loaded_tools() {
            if let Some(tool) = self.get(&name)
                && self.waits_spec(tool.spec())
                && !self.is_hidden(&name)
            {
                specs.push(tool.spec().schema());
            }
        }
        specs
    }

    fn static_specs(&self) -> Vec<ToolSchema> {
        Self::schemas(
            self.tools
                .iter()
                .filter(|tool| !self.is_hidden(&tool.spec().name) && !self.waits_spec(tool.spec())),
        )
    }

    fn waiting_specs(&self) -> Vec<ToolSchema> {
        Self::schemas(
            self.tools
                .iter()
                .filter(|tool| !self.is_hidden(&tool.spec().name) && self.waits_spec(tool.spec())),
        )
    }

    fn prepare(&self, call: &ToolCall) -> Result<PreparedCall, Box<ToolResult>> {
        let name = self.canonical_name(&call.name);
        // Preparing changes nothing: the caller loads a refused tool once the batch has run.
        let Some(tool) = self.get(&name) else {
            let available: Vec<String> = self.specs().into_iter().map(|spec| spec.name).collect();
            return Err(Box::new(ToolResult {
                data: Some(json!({ "errorKind": "unknown_tool" })),
                ..fail(format!(
                    "Unknown tool: {}. Available tools: {}",
                    call.name,
                    available.join(", ")
                ))
            }));
        };
        if self.unloaded(&name) {
            return Err(Box::new(tool_search::not_loaded(tool.spec())));
        }
        let check = |args: &Value| checked(tool.as_ref(), args).map(drop);
        let repaired = repair_tool_input(tool.spec(), call.args.clone(), &check);
        if let Some(correction) = repaired.correction {
            return Err(Box::new(ToolResult {
                duration_ms: Some(0.0),
                ..invalid_args(correction)
            }));
        }
        // Defaults and normalized values are part of the operation being authorized.
        let changed = name != call.name || !repaired.notes.is_empty();
        let args: JsonObject = repaired.input;
        match checked(tool.as_ref(), &Value::Object(args)) {
            Ok(args) if args.is_object() || tool.spec().source == ToolSource::Mcp => {
                let call = ToolCall {
                    name,
                    args,
                    ..call.clone()
                };
                Ok(PreparedCall {
                    call,
                    tool,
                    repaired: changed,
                })
            }
            _ => Err(Box::new(invalid_args(
                "Tool arguments must produce an object",
            ))),
        }
    }

    fn run(&self, call: PreparedCall, context: ToolContext) -> BoxFuture<'static, ToolResult> {
        let denied = self
            .options
            .authorize
            .as_ref()
            .and_then(|authorize| authorize(&call.tool, &context));
        if let Some(denied) = denied {
            return Box::pin(async move {
                ToolResult {
                    data: Some(json!({ "kind": "permission" })),
                    ..fail(denied)
                }
            });
        }
        let limits = *self.limits.lock().unwrap_or_else(PoisonError::into_inner);
        Box::pin(run::run(call, context, limits))
    }
}
