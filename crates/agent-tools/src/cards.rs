//! Cards an agent puts into its answer.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::redact::redact;
use fl_base::{Result, paths::canonical_path};
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_ports::{Tool, ToolContext, ToolFailureKind, tool_failure};
use fl_proto::file_preview::{PreviewKind, file_type_from_path};
use fl_proto_services::agent_cards::{AgentCard, CardFinding, FileCardItem};
use fl_tool_util::{
    SearchContext, can_read_search_path, display_path, is_inside, resolve_tool_path,
    windows_reserved_path_error,
};
use serde::Deserialize;

use crate::app_tool::{shown, tool};
use crate::host::AgentHost;

pub(crate) fn card(output: impl Into<String>, data: &AgentCard) -> Result<ToolResult> {
    let data =
        serde_json::to_value(data).map_err(|error| fl_base::Error::internal(error.to_string()))?;
    shown(output, data)
}

/// The same boundary as `read`: the project, the scratch folder and approved external folders.
async fn sendable(input: &str, context: &ToolContext) -> Result<FileCardItem> {
    let refused = |kind, message: String| tool_failure(kind, &message);
    if let Some(reserved) = windows_reserved_path_error(input, cfg!(windows)) {
        return Err(refused(ToolFailureKind::Validation, reserved));
    }
    let requested = resolve_tool_path(&context.cwd, input);
    let Ok(info) = tokio::fs::metadata(&requested).await else {
        return Err(refused(
            ToolFailureKind::Validation,
            format!("File not found: {input}. Check the path and send again."),
        ));
    };
    if !info.is_file() {
        return Err(refused(
            ToolFailureKind::Validation,
            format!("{input} is not a file. Send the files inside it."),
        ));
    }
    // The canonical target, so a link inside the project cannot hand out a file outside it.
    let path = canonical_path(&requested)?;
    let mut roots: Vec<PathBuf> = context
        .scratch_dir
        .iter()
        .map(|dir| dir.to_path_buf())
        .collect();
    roots.extend(context.authorized_external_paths.iter().cloned());
    if !is_inside(&context.cwd, &path, &roots)
        || !can_read_search_path(&SearchContext::from(context), &path, "send_file").await
    {
        return Err(refused(
            ToolFailureKind::Permission,
            format!(
                "{input} may not be read here. Send files from the project or the scratch folder."
            ),
        ));
    }
    let shown_path = path.to_string_lossy().into_owned();
    Ok(FileCardItem {
        shown: display_path(&context.cwd, &path),
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        bytes: info.len(),
        media_type: file_type_from_path(&shown_path)
            .filter(|kind| kind.kind == PreviewKind::Image)
            .map(|kind| kind.mime.to_owned()),
        outside: !is_inside(&context.cwd, &path, &[]),
        path: shown_path,
    })
}

#[derive(Deserialize)]
struct SendFile {
    paths: Vec<String>,
    caption: Option<String>,
}

#[derive(Deserialize)]
struct NewChat {
    title: String,
    brief: String,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct Findings {
    findings: Vec<CardFinding>,
}

#[derive(Deserialize)]
struct Chapter {
    title: String,
    summary: Option<String>,
}

fn hidden(text: &str) -> String {
    redact(text).into_owned()
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/send_file.json"), |_, args: SendFile, context| async move {
            // All or nothing: a card that silently drops a file would mislead.
            let mut files = Vec::new();
            for path in &args.paths {
                files.push(sendable(path, &context).await?);
            }
            let lines: Vec<_> = files
                .iter()
                .map(|file| format!("- path: {}\n  bytes: {}", file.shown, file.bytes))
                .collect();
            card(
                format!("The user now sees these files as cards:\n{}", lines.join("\n")),
                &AgentCard::FileCards {
                    caption: args.caption.as_deref().map(hidden),
                    files,
                },
            )
        })?
        .needs(PermissionAction::Read)
        .trim(&["caption"])
        .shared(),
        tool(host, fl_base::schema!("tools/suggest_new_chat.json"), |_, args: NewChat, _| async move {
            card(
                "The user now sees a card with a Start button. Nothing runs unless they press it. Continue your own task.",
                &AgentCard::ChatCard {
                    chat_id: format!("s_{}", fl_base::hash::uuid()),
                    title: hidden(&args.title),
                    brief: hidden(&args.brief),
                    reason: args.reason.as_deref().map(hidden),
                },
            )
        })?
        .trim(&["title", "brief", "reason"])
        .shared(),
        tool(host, fl_base::schema!("tools/report_findings.json"), |_, args: Findings, _| async move {
            let blank = |text: &str| fl_base::strings::trim(text).is_empty();
            if args.findings.iter().any(|one| blank(&one.summary) || blank(&one.failure)) {
                return Err(tool_failure(
                    ToolFailureKind::Validation,
                    "Every finding needs a summary and a failure.",
                ));
            }
            let findings: Vec<CardFinding> = args
                .findings
                .into_iter()
                .map(|mut finding| {
                    finding.summary = hidden(fl_base::strings::trim(&finding.summary));
                    finding.failure = hidden(fl_base::strings::trim(&finding.failure));
                    finding
                })
                .collect();
            card(
                format!(
                    "The user now sees {} findings as cards. Do not repeat them in your text.",
                    findings.len()
                ),
                &AgentCard::FindingsCard { findings },
            )
        })?
        .shared(),
        tool(host, fl_base::schema!("tools/mark_chapter.json"), |_, args: Chapter, _| async move {
            card(
                "Chapter marked.",
                &AgentCard::ChapterCard {
                    title: hidden(&args.title),
                    summary: args.summary.as_deref().map(hidden),
                },
            )
        })?
        .trim(&["title", "summary"])
        .shared(),
    ])
}
