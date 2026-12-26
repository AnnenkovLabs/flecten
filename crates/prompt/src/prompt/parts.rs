//! The parts of a prompt in the order the model reads them.

use std::path::Path;

use fl_base::strings::{one_line, trim};
use fl_base::{Error, Result};
use fl_context::{DEFAULT_PROMPT_BUDGET_TOKENS, InstructionBundle, PromptBudgetPart, prefix_hash};
use fl_events::event::RunRole;
use fl_events::prompt_stamp::HarnessArchetype;
use fl_events::provider::ToolSchema;
use fl_ports::PromptTextPart;

use super::{BuildPromptOptions, ResponseFormat};

const BATCH_EXEC_PROMPT: &str = r#"## Batching with `batch_exec`

For 3+ file reads, search+filter, multi-file edits, or edit+test in one turn, use `batch_exec` (also exposes `grep`/`glob` when hidden at top level):
```ts
const hits = await grep("targetSymbol", "src");
const files = await mapLimit(paths, 8, (p) => read(p));
await edit("src/a.ts", "old", "next"); return (await bash("bun test")).output;
```"#;

const GUIDED_PLAN: &str = "Before your first file edit, write a concise 3-line plan: target files, root cause, and verification command.";

/// The harness prompt of a role.
pub(super) struct Base {
    pub text: String,
    english: bool,
}

/// A run without the desktop UI gets the lean prompt.
fn is_plain(options: &BuildPromptOptions) -> bool {
    options.headless || options.response_format == Some(ResponseFormat::Plain)
}

/// `base.md` of the override folder, else of the folder beside the program, else the built-in one.
fn base_file() -> String {
    let beside = || Some(std::env::current_exe().ok()?.parent()?.join("prompts"));
    [fl_base::paths::prompts_override(), beside()]
        .into_iter()
        .flatten()
        .find_map(|folder| std::fs::read_to_string(folder.join("base.md")).ok())
        .unwrap_or_else(|| fl_base::prompt!("base.md").into_owned())
}

impl Base {
    pub(super) fn of(options: &BuildPromptOptions) -> Self {
        let minimal = options.benchmark
            && options.archetype == Some(HarnessArchetype::FrontierMinimal)
            && options.role.is_none();
        let text = match options.role {
            Some(RunRole::Talker) => fl_base::prompt!("talker.md").into_owned(),
            Some(RunRole::Worker) => fl_base::prompt!("worker.md").into_owned(),
            None if minimal => fl_base::prompt!("minimal-base.md").into_owned(),
            None if is_plain(options) => fl_base::prompt!("headless-base.md").into_owned(),
            None => base_file(),
        };
        let english = options.role.is_some()
            || is_plain(options)
            || text == fl_base::prompt!("base.md").as_ref();
        Self { text, english }
    }
}

fn required(id: &str, text: impl Into<String>, english: bool) -> PromptBudgetPart {
    PromptBudgetPart {
        id: id.to_owned(),
        part: PromptTextPart {
            text: text.into(),
            english,
            ..PromptTextPart::default()
        },
        required: true,
        ..PromptBudgetPart::default()
    }
}

fn environment(cwd: &Path, git: Option<String>) -> String {
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let now = fl_base::time::now_ms();
    let day = fl_base::time::local_day(now);
    let zone = fl_base::time::time_zone_label(now);
    let template = fl_base::prompt!("time/environment.md", trim);
    let time = fl_base::strings::fill(&template, &[("date", &day), ("zone", &zone)]);
    let mut text = format!(
        "# Environment\n\nWorking directory: {}\nPlatform: {platform}\n{time}",
        cwd.display()
    );
    if let Some(git) = git {
        text.push_str("\n\n");
        text.push_str(&git);
    }
    text
}

/// The tool schemas as the prompt budget and the hash count them.
pub(super) fn schemas_text(tools: &[ToolSchema]) -> Result<String> {
    let value = serde_json::to_value(tools)
        .map_err(|error| Error::internal(format!("tool schemas: {error}")))?;
    Ok(fl_base::json::stringify(&value))
}

pub(super) fn assemble(
    cwd: &Path,
    options: &BuildPromptOptions,
    schemas: &str,
    base: &Base,
    instructions: &InstructionBundle,
    git: Option<String>,
    repo_map: Option<String>,
) -> Vec<PromptBudgetPart> {
    let plain = is_plain(options);
    let fixed = |id: &str, text: &str| required(id, trim(text), true);
    let mut parts = vec![required("base", trim(&base.text), base.english)];
    if options.response_format != Some(ResponseFormat::Structured) && !plain {
        let format = match options.role {
            Some(RunRole::Worker) => fl_base::prompt!("worker-response.md"),
            _ => fl_base::prompt!("response-summary.md"),
        };
        parts.push(fixed("response-format", &format));
    }
    if plain && options.archetype == Some(HarnessArchetype::GuidedSmall) {
        parts.push(fixed("guided-plan", GUIDED_PLAN));
    }
    if matches!(options.project_root, Some(None)) {
        parts.push(fixed("projectless", &fl_base::prompt!("projectless.md")));
    }
    let has = |name: &str| options.tools.iter().flatten().any(|tool| tool.name == name);
    if has("batch_exec") {
        parts.push(fixed("batch-exec", BATCH_EXEC_PROMPT));
    }
    if !options.read_only_memory && has("memory") {
        parts.push(fixed("memory", &fl_base::prompt!("memory.md")));
    }
    if has("context") {
        parts.push(fixed(
            "context-pages",
            &fl_base::prompt!("context-pages.md"),
        ));
    }
    for (index, section) in options.sections.iter().enumerate() {
        if trim(&section.text).is_empty() {
            continue;
        }
        parts.push(PromptBudgetPart {
            id: section
                .id
                .clone()
                .unwrap_or_else(|| format!("section-{}", index + 1)),
            part: PromptTextPart {
                text: section.text.clone(),
                session_frozen: section.session_frozen,
                ..PromptTextPart::default()
            },
            required: section.required,
            fit: section.fit.clone(),
            ..PromptBudgetPart::default()
        });
    }
    if !instructions.text.is_empty() {
        let text = format!("# Instructions\n\n{}", instructions.text);
        parts.push(required(
            "instructions",
            text,
            instructions.sources.is_empty(),
        ));
    }
    if let Some(map) = repo_map {
        let mut part = fixed("repo-map", &map);
        part.required = false;
        part.part.session_frozen = true;
        parts.push(part);
    }
    let mut last = required("environment", environment(cwd, git), true);
    last.part.dynamic = true;
    parts.push(last);
    if options
        .tools
        .as_ref()
        .is_some_and(|tools| !tools.is_empty())
    {
        let mut schemas = required("tool-schemas", schemas, false);
        schemas.external = true;
        parts.push(schemas);
    }
    parts
}

/// The cap of the environment variable, or the usual one.
pub fn configured_budget() -> u64 {
    fl_base::env::product("PROMPT_BUDGET_TOKENS")
        .and_then(|raw| {
            let digits = raw.trim().trim_start_matches('+');
            let end = digits
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(digits.len());
            digits[..end].parse().ok()
        })
        .filter(|tokens| *tokens > 0)
        .unwrap_or(DEFAULT_PROMPT_BUDGET_TOKENS)
}

/// A hash that ignores how the text is spaced.
fn blind_hash(text: &str, digits: usize) -> String {
    let mut hash = prefix_hash(&one_line(text), "");
    hash.truncate(digits);
    hash
}

/// Version of a system text.
pub fn prompt_version(system: &str) -> String {
    format!("v1-{}", blind_hash(system, 16))
}

pub(super) fn base_version(base: &str) -> String {
    format!("base-{}", blind_hash(base, 12))
}
