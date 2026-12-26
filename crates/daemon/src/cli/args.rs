use std::path::{Path, PathBuf};

use fl_proto::access_mode::AccessMode;
use fl_proto::difficulty::Difficulty;
use fl_proto::reasoning_effort::ReasoningEffort;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Text,
    Json,
    StreamJson,
    Atif,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Headless,
    Acp,
    Rpc,
}

#[derive(Debug, Clone)]
pub(super) struct Options {
    pub prompt: Option<String>,
    pub cwd: PathBuf,
    pub session_id: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub output_format: Format,
    pub mode: Mode,
    pub plan: bool,
    pub help: bool,
    pub headless: bool,
    pub benchmark: bool,
    pub single_session: bool,
    pub access_mode: Option<AccessMode>,
    pub no_sandbox: bool,
    pub no_checkpoints: bool,
    pub no_telemetry: bool,
    pub no_memory: bool,
    pub no_critic: bool,
    pub archetype: Option<String>,
    pub state_dir: Option<PathBuf>,
    pub max_turns: Option<u64>,
    pub max_cost_usd: Option<f64>,
    pub timeout_ms: Option<u64>,
    pub reasoning: Option<ReasoningEffort>,
    pub difficulty: Option<Difficulty>,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
}

pub(super) const ARCHETYPES: [&str; 3] = ["frontier-minimal", "structured-open", "guided-small"];

fn positive_int(raw: &str, flag: &str) -> Result<u64, String> {
    let value = raw.trim().parse::<u64>().ok().filter(|value| *value > 0);
    value.ok_or_else(|| format!("Invalid {flag}: expected a positive integer, got \"{raw}\""))
}

fn positive_number(raw: &str, flag: &str) -> Result<f64, String> {
    let value = raw.trim().parse::<f64>().ok();
    let value = value.filter(|value| value.is_finite() && *value > 0.0);
    value.ok_or_else(|| format!("Invalid {flag}: expected a positive number, got \"{raw}\""))
}

/// `provider/model` in one argument names both.
pub(super) fn split_model(value: &str, provider: &mut Option<String>, model: &mut Option<String>) {
    match value.split_once('/') {
        Some((first, rest)) if !first.is_empty() && provider.is_none() => {
            *provider = Some(first.to_owned());
            *model = Some(rest.to_owned());
        }
        _ => *model = Some(value.to_owned()),
    }
}

pub(super) fn parse(argv: &[String], cwd: &Path) -> Result<Options, String> {
    let mut o = Options {
        prompt: None,
        cwd: cwd.to_owned(),
        session_id: None,
        provider: None,
        model: None,
        output_format: Format::Text,
        mode: Mode::Headless,
        plan: false,
        help: false,
        headless: false,
        benchmark: false,
        single_session: true,
        access_mode: None,
        no_sandbox: false,
        no_checkpoints: false,
        no_telemetry: false,
        no_memory: false,
        no_critic: false,
        archetype: None,
        state_dir: None,
        max_turns: None,
        max_cost_usd: None,
        timeout_ms: None,
        reasoning: None,
        difficulty: None,
        base_url: None,
        api_key: None,
    };
    let absolute = |value: String| -> PathBuf {
        let path = cwd.join(value);
        std::path::absolute(&path)
            .map(|path| path.components().collect())
            .unwrap_or(path)
    };
    let mut positional: Vec<String> = Vec::new();
    let mut args = argv.iter();
    while let Some(arg) = args.next() {
        let flag = arg.as_str();
        let mut value = || -> Result<String, String> {
            let next = args.next().cloned();
            next.ok_or_else(|| format!("Missing value for {flag}"))
        };
        let invalid = |value: &str| format!("Invalid {flag}: \"{value}\"");
        match flag {
            "--" => {
                positional.extend(args.by_ref().cloned());
                break;
            }
            "-h" | "--help" => o.help = true,
            "--plan" => o.plan = true,
            "--headless" => o.headless = true,
            "--single-session" => o.single_session = true,
            "--conversation" => o.single_session = false,
            "--no-sandbox" => o.no_sandbox = true,
            "--no-checkpoints" => o.no_checkpoints = true,
            "--no-telemetry" => o.no_telemetry = true,
            "--no-memory" => o.no_memory = true,
            "--no-critic" => o.no_critic = true,
            "--benchmark" => {
                o.benchmark = true;
                o.headless = true;
                o.single_session = true;
                o.access_mode = Some(AccessMode::Full);
                o.no_sandbox = true;
                o.no_checkpoints = true;
                o.no_telemetry = true;
                o.no_memory = true;
            }
            "-p" | "--prompt" => o.prompt = Some(value()?),
            "--cwd" => o.cwd = absolute(value()?),
            "--session" => o.session_id = Some(value()?),
            "--provider" => o.provider = Some(value()?),
            "--model" => split_model(&value()?, &mut o.provider, &mut o.model),
            "--archetype" => {
                let name = value()?;
                if name != "auto" {
                    if !ARCHETYPES.contains(&name.as_str()) {
                        return Err(invalid(&name));
                    }
                    o.archetype = Some(name);
                }
            }
            "--output-format" => {
                let name = value()?;
                o.output_format = match name.as_str() {
                    "text" => Format::Text,
                    "json" => Format::Json,
                    "stream-json" => Format::StreamJson,
                    "atif" => Format::Atif,
                    _ => return Err(invalid(&name)),
                };
            }
            "--mode" => {
                let name = value()?;
                o.mode = match name.as_str() {
                    "headless" => Mode::Headless,
                    "acp" => Mode::Acp,
                    "rpc" => Mode::Rpc,
                    _ => return Err(invalid(&name)),
                };
            }
            "--access-mode" => {
                let name = value()?;
                let mode = AccessMode::ALL.iter().copied().find(|m| m.as_str() == name);
                let mode = mode.ok_or_else(|| invalid(&name))?;
                o.access_mode = Some(mode);
                o.no_sandbox |= mode == AccessMode::Full;
            }
            "--state-dir" => o.state_dir = Some(absolute(value()?)),
            "--max-turns" => o.max_turns = Some(positive_int(&value()?, flag)?),
            "--max-cost" => o.max_cost_usd = Some(positive_number(&value()?, flag)?),
            "--timeout" => o.timeout_ms = Some(positive_int(&value()?, flag)?),
            "--reasoning" => {
                let name = value()?;
                let effort = ReasoningEffort::from_name(&name).ok_or_else(|| invalid(&name))?;
                o.reasoning = Some(effort);
            }
            "--difficulty" => {
                let name = value()?;
                let found = Difficulty::ALL.iter().copied().find(|d| d.as_str() == name);
                o.difficulty = Some(found.ok_or_else(|| invalid(&name))?);
            }
            "--base-url" => o.base_url = Some(value()?),
            "--api-key" => o.api_key = Some(value()?),
            other if other.starts_with('-') => return Err(format!("Unknown option: {other}")),
            other => positional.push(other.to_owned()),
        }
    }
    if o.prompt.as_deref().is_none_or(str::is_empty) && !positional.is_empty() {
        o.prompt = Some(positional.join(" "));
    }
    Ok(o)
}
