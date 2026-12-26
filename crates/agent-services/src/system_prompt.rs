//! The system prompt of a session with its version, hash and budget. Base prompt, instructions,
//! skills, MCP instructions and tool schemas share one limit, so they never fill the window before
//! the first request: optional sections are trimmed first.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use fl_app_config::{TOOL_SEARCH_SECTION_ID, tool_search_section};
use fl_base::{BoxFuture, Result, env};
use fl_config::{HarnessConfig, context_window};
use fl_context::{PROFILE_4, estimate_tokens};
use fl_events::event::RunRole;
use fl_events::prompt_stamp::PromptStamp;
use fl_ports::{CodeSymbols, PromptTextPart, SessionOptions, TOOL_SEARCH, ToolRegistry};
use fl_prompt::{BuildPromptOptions, PromptSection, ResponseFormat, build_prompt, prompt_stamp};
use fl_session::{compile_model_profile, is_frontier_model, tools_wait_up_to};

/// A built system prompt as a session takes it.
#[derive(Debug, Clone, Default)]
pub struct SystemPrompt {
    pub system: Arc<str>,
    pub system_parts: Arc<Vec<PromptTextPart>>,
    pub stamp: Arc<PromptStamp>,
}

/// The copy of an equal value that some chat already holds, or this one.
fn shared<T: PartialEq + ?Sized>(held: &Mutex<Vec<Weak<T>>>, new: Arc<T>) -> Arc<T> {
    let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
    held.retain(|one| one.strong_count() > 0);
    if let Some(same) = held
        .iter()
        .filter_map(Weak::upgrade)
        .find(|one| **one == *new)
    {
        return same;
    }
    held.push(Arc::downgrade(&new));
    new
}

impl SystemPrompt {
    /// Gives a session this prompt.
    pub fn apply(&self, options: &mut SessionOptions) {
        options.system = self.system.clone();
        options.system_parts = Some(self.system_parts.clone());
        options.prompt_stamp = Some(self.stamp.clone());
    }
}

/// What a system prompt is built from.
pub struct SystemPromptInput {
    pub cwd: PathBuf,
    pub config: Arc<HarnessConfig>,
    pub sections: Vec<PromptSection>,
    pub tools: Arc<dyn ToolRegistry>,
    pub role: Option<RunRole>,
    /// `None` is the working directory; `Some(None)` turns project instructions off.
    pub project_root: Option<Option<PathBuf>>,
    pub symbols: Option<Arc<dyn CodeSymbols>>,
    /// `None` follows `FLECTEN_CLI_HEADLESS`.
    pub headless: Option<bool>,
    /// `None` follows `FLECTEN_BENCHMARK`.
    pub benchmark: Option<bool>,
    /// The shape of a headless answer of a single agent; plain when absent.
    pub response_format: Option<ResponseFormat>,
    /// Takes the last git snapshot: the caller knows the dynamic block will not be read.
    pub reuse_git: bool,
    /// `None` maps the repository except for a Talker or with `FLECTEN_NO_REPO_MAP`.
    pub repo_map: Option<bool>,
}

impl SystemPromptInput {
    /// A single agent with everything the environment says.
    pub fn new(cwd: PathBuf, config: Arc<HarnessConfig>, tools: Arc<dyn ToolRegistry>) -> Self {
        Self {
            cwd,
            config,
            sections: Vec::new(),
            tools,
            role: None,
            project_root: None,
            symbols: None,
            headless: None,
            benchmark: None,
            response_format: None,
            reuse_git: false,
            repo_map: None,
        }
    }
}

fn flag(name: &str) -> bool {
    env::text(name).as_deref() == Some("1")
}

/// Builds the system prompt.
pub fn system_prompt(input: SystemPromptInput) -> BoxFuture<'static, Result<SystemPrompt>> {
    Box::pin(async move {
        let config = input.config;
        let headless = input
            .headless
            .unwrap_or_else(|| flag("FLECTEN_CLI_HEADLESS"));
        let benchmark = input.benchmark.unwrap_or_else(|| flag("FLECTEN_BENCHMARK"));
        let provider = Some(config.provider.as_str());
        let profile = compile_model_profile(&config.model, provider);
        let window = context_window(&config);
        let mut tools = input.tools;
        if flag("FLECTEN_NO_MEMORY") {
            tools = tools.without(&HashSet::from(["memory".to_owned()]));
        }
        let waits = tools_wait_up_to(&config.model, provider, Some(window));
        let tools = tools.for_model(waits);
        let more = tool_search_section(tools.as_ref(), is_frontier_model(&config.model, provider));
        let mut specs = tools.specs();
        if headless {
            specs.retain(|spec| spec.name != "ask");
        }
        // The names of waiting tools come on top, so a large MCP server cannot crowd out skills.
        let waiting = specs
            .iter()
            .find(|spec| spec.name == TOOL_SEARCH)
            .map_or("", |spec| spec.description.as_str());
        let mut max_tokens =
            config.context.prompt_budget + estimate_tokens(waiting, PROFILE_4).tokens;
        if window > 0 {
            max_tokens = max_tokens.min(window / 2);
        }
        let repo_map = input
            .repo_map
            .unwrap_or_else(|| input.role != Some(RunRole::Talker) && !flag("FLECTEN_NO_REPO_MAP"));
        let mut sections = input.sections;
        sections.extend(more.map(|text| PromptSection {
            id: Some(TOOL_SEARCH_SECTION_ID.to_owned()),
            text,
            required: true,
            session_frozen: true,
            ..PromptSection::default()
        }));
        let bare = headless && input.role.is_none();
        let built = build_prompt(
            &input.cwd,
            BuildPromptOptions {
                sections,
                tools: Some(specs),
                max_prompt_tokens: Some(max_tokens),
                archetype: Some(profile.archetype),
                benchmark,
                project_root: input.project_root,
                reuse_git: input.reuse_git,
                role: input.role,
                repo_map,
                symbols: input.symbols,
                headless: bare,
                response_format: bare
                    .then(|| input.response_format.unwrap_or(ResponseFormat::Plain)),
                ..BuildPromptOptions::default()
            },
        )
        .await?;
        let stamp = prompt_stamp(&built, max_tokens);
        static TEXTS: Mutex<Vec<Weak<str>>> = Mutex::new(Vec::new());
        static PARTS: Mutex<Vec<Weak<Vec<PromptTextPart>>>> = Mutex::new(Vec::new());
        Ok(SystemPrompt {
            system: shared(&TEXTS, built.system.into()),
            system_parts: shared(&PARTS, Arc::new(built.system_parts)),
            stamp: Arc::new(stamp),
        })
    })
}
