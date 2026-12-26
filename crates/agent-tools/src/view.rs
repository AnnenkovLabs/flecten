//! The open window: what the person sees, its panes, notifications and settings.

mod change;
mod settable;
mod settings;
mod text;

use std::path::{Component, Path};
use std::sync::Arc;

use fl_base::paths::{resolve, resolve_from};
use fl_base::{Error, Result};
use fl_events::ToolResult;
use fl_ports::{CommandBus, Tool, ToolContext, codes};
use fl_proto::agent_ui::{AgentUiAction, AgentUiPane, ChatPlace, SettingsPage};
use serde::Deserialize;
use serde_json::Value;

use crate::app_tool::{AppTool, ok, tool};
use crate::host::AgentHost;

async fn act(host: &AgentHost, context: &ToolContext, action: AgentUiAction) -> Result<ToolResult> {
    let session = context.owner_session();
    let data = host.ui(session, action, context.signal.clone()).await?;
    ok(text::markdown(&Value::Object(data)))
}

fn in_project(cwd: &Path, path: &str) -> Result<String> {
    let root = resolve(cwd);
    let full = resolve_from(&root, Path::new(path));
    let inside = full
        .strip_prefix(&root)
        .is_ok_and(|inner| !matches!(inner.components().next(), Some(Component::ParentDir)));
    if !inside {
        return Err(Error::invalid(format!(
            "{path} is outside this project. Give a path inside {}.",
            cwd.display()
        )));
    }
    Ok(full.to_string_lossy().into_owned())
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
struct Pane {
    pane: AgentUiPane,
    path: Option<String>,
    line: Option<u64>,
    id: Option<String>,
}

#[derive(Deserialize)]
struct Sidebar {
    open: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenChat {
    chat_id: String,
    place: ChatPlace,
}

#[derive(Deserialize)]
struct Page {
    page: Option<SettingsPage>,
}

#[derive(Deserialize)]
struct File {
    path: String,
    line: Option<u64>,
}

#[derive(Deserialize)]
struct Draft {
    text: String,
}

#[derive(Deserialize)]
struct Notify {
    message: String,
}

#[derive(Deserialize)]
struct Appearance {
    theme: Option<String>,
    language: Option<String>,
    scale: Option<f64>,
}

async fn notify(host: Arc<AgentHost>, args: Notify, context: ToolContext) -> Result<ToolResult> {
    let action = AgentUiAction::Notify {
        title: "Flecten".to_owned(),
        message: args.message,
    };
    let session = context.owner_session();
    match host.ui(session, action, context.signal.clone()).await {
        Ok(data) => ok(if data.get("shown").is_some_and(truthy) {
            "The notification was shown."
        } else {
            "Skipped: the person is looking at this chat, so say it in your answer."
        }),
        Err(error) if error.code == codes::NO_WINDOW => ok(
            "No desktop window confirmed the notification. Paired phones with notifications on still receive it.",
        ),
        Err(error) => Err(error),
    }
}

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false)) && value != 0 && value != ""
}

fn window_tools(host: &Arc<AgentHost>) -> Result<Vec<AppTool>> {
    Ok(vec![
        tool(
            host,
            fl_base::schema!("tools/see_what_user_has_open.json"),
            |host, _: Nothing, context| async move { act(&host, &context, AgentUiAction::Layout).await },
        )?,
        tool(
            host,
            fl_base::schema!("tools/window_open_pane.json"),
            |host, args: Pane, context| async move {
                let action = AgentUiAction::PaneOpen {
                    pane: args.pane,
                    path: args.path,
                    line: args.line,
                    id: args.id,
                };
                act(&host, &context, action).await
            },
        )?,
        tool(
            host,
            fl_base::schema!("tools/window_close_pane.json"),
            |host, _: Nothing, context| async move {
                act(&host, &context, AgentUiAction::PaneClose).await
            },
        )?,
        tool(
            host,
            fl_base::schema!("tools/window_sidebar.json"),
            |host, args: Sidebar, context| async move {
                act(&host, &context, AgentUiAction::Sidebar { open: args.open }).await
            },
        )?,
        tool(
            host,
            fl_base::schema!("tools/window_open_chat.json"),
            |host, args: OpenChat, context| async move {
                let action = AgentUiAction::ChatOpen {
                    session_id: args.chat_id,
                    place: args.place,
                };
                act(&host, &context, action).await
            },
        )?,
        tool(
            host,
            fl_base::schema!("tools/window_open_settings.json"),
            |host, args: Page, context| async move {
                act(
                    &host,
                    &context,
                    AgentUiAction::SettingsOpen { page: args.page },
                )
                .await
            },
        )?,
        tool(
            host,
            fl_base::schema!("tools/show_in_file_manager.json"),
            |host, args: File, context| async move {
                let path = in_project(&context.cwd, &args.path)?;
                act(&host, &context, AgentUiAction::Reveal { path }).await
            },
        )?,
        tool(
            host,
            fl_base::schema!("tools/open_in_external_editor.json"),
            |host, args: File, context| async move {
                let path = in_project(&context.cwd, &args.path)?;
                act(
                    &host,
                    &context,
                    AgentUiAction::Editor {
                        path,
                        line: args.line,
                    },
                )
                .await
            },
        )?,
        tool(
            host,
            fl_base::schema!("tools/write_draft_in_prompt_input.json"),
            |host, args: Draft, context| async move {
                act(&host, &context, AgentUiAction::Draft { text: args.text }).await
            },
        )?
        .trim(&["text"]),
        tool(host, fl_base::schema!("tools/notify_user.json"), notify)?.single_line("message"),
        tool(
            host,
            fl_base::schema!("tools/appearance_read.json"),
            |host, _: Nothing, context| async move {
                act(&host, &context, AgentUiAction::AppearanceRead).await
            },
        )?,
        tool(
            host,
            fl_base::schema!("tools/appearance_change.json"),
            |host, args: Appearance, context| async move {
                let action = AgentUiAction::AppearanceChange {
                    theme: args.theme,
                    language: args.language,
                    scale: args.scale,
                };
                act(&host, &context, action).await
            },
        )?,
    ])
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    let mut tools: Vec<_> = window_tools(host)?
        .into_iter()
        .map(AppTool::shared)
        .collect();
    tools.extend(settings::tools(host)?);
    Ok(tools)
}

#[cfg(test)]
mod tests {
    use super::in_project;
    use std::path::Path;

    #[test]
    fn a_path_stays_inside_the_project() {
        let cwd = Path::new("/work/app");
        assert!(in_project(cwd, "src/a.rs").is_ok());
        assert!(in_project(cwd, "..hidden").is_ok());
        assert!(in_project(cwd, "../other").is_err());
        assert!(in_project(cwd, "/work/application").is_err());
    }
}
