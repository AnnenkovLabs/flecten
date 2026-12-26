//! `flecten-agent -p`, `--mode acp|rpc` and `calibrate`: one run without a window.

mod acp;
mod args;
mod atif;
mod calibrate;
mod config;
mod run;
#[cfg(test)]
mod tests;

use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

use self::args::{Mode, Options};

const HELP: &str = "Flecten Headless CLI

Usage:
  flecten -p \"<prompt>\" [options]
  flecten calibrate <model> [options]
  flecten host <start|status|restart|stop|send|tail|close> [options]
  flecten --mode acp [--cwd <dir>]
  flecten --mode rpc [--cwd <dir>]

Options:
  -p, --prompt <text>           Prompt to execute (or pipe via stdin)
  --cwd <dir>                   Workspace directory (default: current directory)
  --session <id>                Resume an existing session by id
  --provider <id>               Override provider id
  --model <model|provider/id>   Override model (or provider/model)
  --archetype <type>            auto | frontier-minimal | structured-open | guided-small
  --base-url <url>              Override active provider base URL
  --api-key <key>               Override active provider API key
  --reasoning <effort>          none | minimal | low | medium | high | xhigh | max
  --difficulty <mode>           standard | cardinal | flash | ux-overthink | crash-test | persistent
  --output-format <fmt>         text | json | stream-json | atif (default: text)
  --mode <mode>                 headless | acp | rpc (default: headless)
  --single-session              Run single autonomous session (default in headless)
  --conversation                Opt in to Talker/Worker conversation mode
  --headless                    Enable lean UX-free headless prompt and toolset
  --benchmark                   Preset: kinetic minimal/structured benchmark mode
  --no-critic                   Disable independent fresh-context diff critic
  --access-mode <mode>          agent | confirm | full
  --no-sandbox                  Disable OS sandbox for bash/terminal execution
  --no-checkpoints              Disable shell shadow checkpoints
  --no-telemetry                Disable telemetry and diagnostics upload
  --no-memory                   Disable project memory injection and capture
  --state-dir <path>            Store .flecten state outside cwd
  --max-turns <n>               Maximum agent turns
  --max-cost <usd>              Maximum cost budget in USD
  --timeout <ms>                Maximum wall-clock runtime in ms
  --plan                        Start in read-only Plan Mode
  -h, --help                    Show this help";

fn out(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

fn complain(text: &str) {
    let _ = writeln!(std::io::stderr(), "{}", fl_base::redact::redact(text));
}

/// Every argument list of the program that is not for the sidecar or the script hosts.
///
/// Call it from a plain `main`, before any thread: a headless run sets variables of the process.
pub fn run_cli(argv: &[String]) -> ExitCode {
    match argv.first().map(String::as_str) {
        Some("calibrate") => return ExitCode::from(calibrate::run(&argv[1..])),
        Some("host") => return crate::host::run_host_cli(&argv[1..]),
        _ => {}
    }
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => {
            complain(&error.to_string());
            return ExitCode::FAILURE;
        }
    };
    let mut options = match args::parse(argv, &cwd) {
        Ok(options) => options,
        Err(error) => {
            complain(&error);
            return ExitCode::from(2);
        }
    };
    if options.help {
        out(&format!("{HELP}\n"));
        return ExitCode::SUCCESS;
    }
    let done = match options.mode {
        Mode::Rpc => run::rpc(&options),
        Mode::Acp => headless(&options),
        Mode::Headless => {
            let prompt = options.prompt.take().map(|p| p.trim().to_owned());
            let prompt = prompt.filter(|p| !p.is_empty()).or_else(piped);
            if prompt.is_none() {
                complain("Error: prompt is required (pass -p \"...\" or pipe stdin).");
                return ExitCode::from(2);
            }
            options.prompt = prompt;
            headless(&options)
        }
    };
    match done {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            complain(&error.message);
            ExitCode::FAILURE
        }
    }
}

fn piped() -> Option<String> {
    let mut input = std::io::stdin();
    if input.is_terminal() {
        return None;
    }
    let mut text = String::new();
    input.read_to_string(&mut text).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn headless(options: &Options) -> fl_base::Result<u8> {
    // Holds the temporary settings until the run is over, however it ends.
    let _prepared = config::prepare(options)?;
    let runtime = tokio::runtime::Runtime::new()?;
    let code = runtime.block_on(run::run(options));
    runtime.shutdown_background();
    code
}
