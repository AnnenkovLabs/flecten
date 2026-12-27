//! The tools of a line and of its background runs.

mod ask;
mod atlas;
mod scout;
mod tasks;
mod threads;

use std::sync::Arc;
use std::time::Duration;

use fl_atlas::lines::{Proposal, propose};
use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result, schema};
use fl_events::ToolResult;
use fl_ports::{
    ArgumentIssue, ArgumentStep, InputSchema, SessionOptions, Tool, ToolContext, ToolRegistry,
    ToolSpec,
};
use fl_proto_services::lines::{LinesReactArgs, LinesSayArgs};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::desktop::desktop_tool;
use crate::line::Line;
use crate::lock;
use crate::notes::Notes;

/// Tools of an ordinary chat that every run of a line has.
const SHARED: [&str; 6] = [
    "read",
    "media_read",
    "grep",
    "glob",
    "web_fetch",
    "web_search",
];
/// Those only its chat has.
const CHAT: [&str; 2] = ["ask", "module"];

/// Runs a call of a tool.
pub(crate) type Run =
    Arc<dyn Fn(Value, ToolContext) -> BoxFuture<'static, Result<ToolResult>> + Send + Sync>;

type Refine = fn(Value) -> Result<Value, Vec<ArgumentIssue>>;

/// A tool made of its schema file and a closure.
struct LineTool {
    spec: ToolSpec,
    /// Set when more is accepted than the model is told.
    accepts: Option<JsonObject>,
    refine: Refine,
    timeout: Option<Duration>,
    run: Run,
}

impl Tool for LineTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        match &self.accepts {
            Some(schema) => InputSchema::Own(schema),
            None => InputSchema::Advertised,
        }
    }

    fn refine(&self, args: Value) -> Result<Value, Vec<ArgumentIssue>> {
        (self.refine)(args)
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        self.timeout
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        (self.run)(args, context)
    }
}

impl LineTool {
    fn new(spec: ToolSpec, run: Run) -> Self {
        Self {
            spec,
            accepts: None,
            refine: Ok,
            timeout: None,
            run,
        }
    }
}

/// A tool that needs nothing but its schema and what it does.
pub(crate) fn line_tool(spec: ToolSpec, run: Run) -> Arc<dyn Tool> {
    Arc::new(LineTool::new(spec, run))
}

/// The arguments the registry has already checked against the schema.
pub(crate) fn arguments<T: DeserializeOwned>(args: Value) -> Result<T> {
    Ok(fl_base::json::read(args)?)
}

fn text(output: String) -> ToolResult {
    ToolResult::ok(output)
}

fn one_emoji(args: Value) -> Result<Value, Vec<ArgumentIssue>> {
    match LinesReactArgs::parse(args.clone()) {
        Ok(_) => Ok(args),
        Err(_) => Err(vec![ArgumentIssue {
            path: vec![ArgumentStep::Key("emoji".to_owned())],
            message: "Send exactly one emoji.".to_owned(),
            unknown_keys: Vec::new(),
        }]),
    }
}

/// `say`, `react`, `watch` and `skill_propose`.
fn chat_tools(line: &Arc<Line>) -> Result<Vec<Arc<dyn Tool>>> {
    let owner = line.clone();
    let say = line_tool(
        ToolSpec::parse(&schema!("tools/say.json"))?,
        Arc::new(move |args, context| {
            let line = owner.clone();
            Box::pin(async move {
                let args: LinesSayArgs = arguments(args)?;
                let id = context.call_id.as_deref().filter(|id| !id.is_empty());
                let id = id.ok_or_else(|| Error::invalid("The call has no id."))?;
                line.speak(id.to_owned(), args).await
            })
        }),
    );
    let owner = line.clone();
    let react = LineTool {
        refine: one_emoji,
        ..LineTool::new(
            ToolSpec::parse(&schema!("tools/react.json"))?,
            Arc::new(move |args, _| {
                let line = owner.clone();
                Box::pin(async move { line.react(arguments(args)?).await })
            }),
        )
    };
    let owner = line.clone();
    let watch = line_tool(
        ToolSpec::parse(&schema!("tools/watch.json"))?,
        Arc::new(move |args, _| {
            let line = owner.clone();
            Box::pin(async move { Ok(text(line.watch_operation(arguments(args)?).await?)) })
        }),
    );
    let owner = line.clone();
    let skill = line_tool(
        ToolSpec::parse(&schema!("tools/skill_propose.json"))?,
        Arc::new(move |args, context| {
            let line = owner.clone();
            Box::pin(async move {
                let proposal = Proposal::parse(args)?;
                propose(&line.book, proposal, &context.signal)
                    .await
                    .map(text)
            })
        }),
    );
    Ok(vec![say, Arc::new(react), watch, skill])
}

/// The tools of the chat of a line, or with `notes` those of a background run, which only reads.
pub(crate) async fn line_tools(
    line: &Arc<Line>,
    base: &SessionOptions,
    notes: Option<Arc<Notes>>,
) -> Result<Arc<dyn ToolRegistry>> {
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    for tool in base.tools.list() {
        let name = tool.spec().name.as_str();
        if name == "atlas" {
            tools.push(match notes {
                Some(_) => atlas::reading(tool)?,
                None => atlas::watched(line.clone(), tool),
            });
        } else if name == "ask" && notes.is_none() {
            tools.push(ask::unhurried(line.clone(), tool));
        } else if SHARED.contains(&name) || (notes.is_none() && CHAT.contains(&name)) {
            tools.push(tool);
        }
    }
    let on_github = lock(&line.book).line.github;
    let github = line.home.github().filter(|_| on_github);
    let github = github.map(|github| github.tool(&line.id, notes.is_some()));
    tools.push(tasks::tasks(line, notes.is_some())?);
    match notes {
        Some(notes) => {
            tools.extend(github);
            tools.extend(scout::tools(notes)?);
        }
        None => {
            tools.extend(desktop_tool(line).await?);
            tools.extend(github);
            let [say, react, watch, skill]: [_; 4] = chat_tools(line)?
                .try_into()
                .map_err(|_| Error::internal("The chat of a line has four own tools."))?;
            let threads = threads::threads(line)?;
            tools.extend([say, react, threads, tasks::delegate(line)?, watch, skill]);
        }
    }
    let shared = base.tools.clone();
    let authorize = move |name: &str, context: &ToolContext| {
        shared.get(name)?;
        shared.authorize(name, context)
    };
    let registry = &line.home.options.registry;
    Ok(registry(tools, base.limits, Arc::new(authorize)))
}
