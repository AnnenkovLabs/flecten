//! The person's Terminal panel: list its tabs, read one, type into a tab of the agent's own.

use std::sync::Arc;
use std::time::Duration;

use fl_base::Result;
use fl_base::markdown::{markdown_code, markdown_value};
use fl_base::paths::{resolve, resolve_from};
use fl_base::redact::redact;
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_exec::Vt100Screen;
use fl_ports::{Tool, ToolContext, ToolRisk};
use fl_proto::terminal::{IdeTerminalResponse, TerminalOwner, TerminalTabInfo};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_tool::{fail, ok, text, tool};
use crate::host::AgentHost;

const SETTLE: Duration = Duration::from_millis(1500);
const SCROLLBACK: usize = 5000;

async fn terminal(host: &AgentHost, args: Value) -> Result<IdeTerminalResponse> {
    host.read("ide.terminal", args, "terminal").await
}

async fn tab_list(host: &AgentHost) -> Result<Vec<TerminalTabInfo>> {
    Ok(terminal(host, json!({"action": "list"}))
        .await?
        .tabs
        .unwrap_or_default())
}

fn state(tab: &TerminalTabInfo) -> String {
    if !tab.running {
        return match tab.exit_code {
            Some(code) => format!("ended with exit code {code}"),
            None => "ended".to_owned(),
        };
    }
    match tab.busy {
        None => "open",
        Some(true) => "a program is running",
        Some(false) => "at the prompt",
    }
    .to_owned()
}

fn opened_by(tab: &TerminalTabInfo) -> &'static str {
    if tab.opened_by_agent == Some(true) {
        "user_terminal_run"
    } else if tab.owner == TerminalOwner::Agent {
        "bash"
    } else {
        "user"
    }
}

/// What the tab shows: the raw stream replayed on a screen, so redrawn lines read as seen.
async fn screen(host: &AgentHost, id: &str, lines: usize) -> Result<String> {
    let reply = terminal(host, json!({"action": "read", "id": id, "cursor": 0})).await?;
    let size = reply
        .tab
        .as_ref()
        .map_or((100, 24), |tab| (tab.cols, tab.rows));
    let clamped = |value: u32| u16::try_from(value).unwrap_or(u16::MAX);
    let mut view = Vt100Screen::new(clamped(size.0), clamped(size.1), SCROLLBACK);
    view.write(&reply.data);
    let rendered = view.render();
    let shown = redact(&rendered);
    let all: Vec<&str> = shown.split('\n').collect();
    Ok(all[all.len().saturating_sub(lines)..].join("\n"))
}

fn shown(tab: &TerminalTabInfo, content: &str, head: String) -> ToolResult {
    let body = if content.is_empty() {
        "Nothing is shown in the tab yet.".to_owned()
    } else {
        markdown_code(content, "text")
    };
    let mut result = ToolResult::ok(format!("{head}\n\n{body}"));
    result.provenance = Some(Provenance {
        source: UntrustedSource::Shell,
        reference: Some(format!("terminal tab {}", tab.id)),
    });
    result
}

/// Commands in the user's tabs run in their own shell, so the OS sandbox cannot hold them.
fn sandboxed(context: &ToolContext) -> bool {
    context
        .current_boundary()
        .os_sandbox
        .is_some_and(|sandbox| sandbox.enabled)
}

fn no_tab(id: &str) -> String {
    format!("There is no terminal tab {id}. List them with user_terminal_tabs.")
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
struct Read {
    tab: Option<String>,
    lines: Option<usize>,
}

#[derive(Deserialize)]
struct Run {
    command: String,
    tab: Option<String>,
    title: Option<String>,
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct Stop {
    tab: String,
}

async fn tabs(host: Arc<AgentHost>, _: Nothing, _: ToolContext) -> Result<ToolResult> {
    let tabs = tab_list(&host).await?;
    if tabs.is_empty() {
        return ok("The Terminal panel has no tabs.");
    }
    let listed: Vec<_> = tabs
        .iter()
        .map(|tab| {
            format!(
                "- tab: {}\n  title: {}\n  folder: {}\n  opened by: {}\n  state: {}",
                tab.id,
                markdown_value(&redact(&tab.title)),
                markdown_value(&redact(&tab.cwd)),
                opened_by(tab),
                state(tab)
            )
        })
        .collect();
    ok(listed.join("\n"))
}

async fn read(host: Arc<AgentHost>, args: Read, _: ToolContext) -> Result<ToolResult> {
    let tabs = tab_list(&host).await?;
    let mut recent: Vec<_> = tabs.iter().collect();
    recent.sort_by_key(|tab| std::cmp::Reverse(tab.last_activity_at));
    let tab = match &args.tab {
        Some(id) => tabs.iter().find(|tab| tab.id == *id),
        None => recent
            .iter()
            .find(|tab| opened_by(tab) == "user")
            .or(recent.first())
            .copied(),
    };
    let Some(tab) = tab else {
        return fail(match &args.tab {
            Some(id) => no_tab(id),
            None => "The Terminal panel has no tabs.".to_owned(),
        });
    };
    let content = screen(&host, &tab.id, args.lines.unwrap_or(80)).await?;
    let head = format!(
        "Tab {} ({}), {}.",
        tab.id,
        markdown_value(&redact(&tab.title)),
        state(tab)
    );
    Ok(shown(tab, &content, head))
}

async fn run(host: Arc<AgentHost>, args: Run, context: ToolContext) -> Result<ToolResult> {
    if args.command.chars().any(|c| c < ' ' || c == '\x7f') {
        return fail("command is one line without control characters.");
    }
    if sandboxed(&context) {
        return fail(
            "The shell sandbox is on, and your terminal tabs would run outside it. Use `bash` with `interactive: true` instead; its tab also shows in the Terminal panel.",
        );
    }
    let used = match args.tab {
        Some(id) => {
            let fields = json!({"action": "run", "id": id, "data": args.command});
            terminal(&host, fields).await?;
            id
        }
        None => {
            let folder = resolve_from(
                &resolve(&context.cwd),
                args.cwd.as_deref().unwrap_or(".").as_ref(),
            );
            let mut fields =
                json!({"action": "create", "agent": true, "cwd": folder.to_string_lossy()});
            if let Some(title) = &args.title {
                fields["title"] = title.as_str().into();
            }
            let Some(tab) = terminal(&host, fields).await?.tab else {
                return fail("The terminal tab did not open.");
            };
            let data = format!("{}\r", args.command);
            let fields = json!({"action": "write", "id": tab.id, "data": data});
            terminal(&host, fields).await?;
            tab.id
        }
    };
    tokio::time::sleep(SETTLE).await;
    context.signal.check()?;
    let Some(tab) = tab_list(&host)
        .await?
        .into_iter()
        .find(|tab| tab.id == used)
    else {
        return fail(format!(
            "Tab {used} was closed right after the command was typed."
        ));
    };
    let content = screen(&host, &tab.id, 40).await?;
    let head = format!(
        "Typed into tab {}; {}. Read it later with user_terminal_read, end it with user_terminal_stop.",
        tab.id,
        state(&tab)
    );
    Ok(shown(&tab, &content, head))
}

async fn stop(host: Arc<AgentHost>, args: Stop, _: ToolContext) -> Result<ToolResult> {
    let id = args.tab;
    let Some(tab) = tab_list(&host).await?.into_iter().find(|tab| tab.id == id) else {
        return fail(no_tab(&id));
    };
    if tab.opened_by_agent != Some(true) {
        return fail(if tab.owner == TerminalOwner::Agent {
            "That tab belongs to `bash`; end it there with op `stop` and its id."
        } else {
            "The user opened that tab. Ask them to stop it, or tell them what to press."
        });
    }
    terminal(&host, json!({"action": "stop", "id": id})).await?;
    ok(format!(
        "Stopped tab {id} and what ran in it. Its output stays visible."
    ))
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(
            host,
            fl_base::schema!("tools/user_terminal_tabs.json"),
            tabs,
        )?
        .reads()
        .from(UntrustedSource::Shell, "terminal tabs")
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/user_terminal_read.json"),
            read,
        )?
        .reads()
        .shared(),
        tool(host, fl_base::schema!("tools/user_terminal_run.json"), run)?
            .needs(PermissionAction::Shell)
            .risky(|args| {
                Some(ToolRisk {
                    label: "Run in your terminal".to_owned(),
                    detail: redact(text(args, "command")).into_owned(),
                })
            })
            .shared(),
        tool(
            host,
            fl_base::schema!("tools/user_terminal_stop.json"),
            stop,
        )?
        .needs(PermissionAction::Shell)
        .shared(),
    ])
}
