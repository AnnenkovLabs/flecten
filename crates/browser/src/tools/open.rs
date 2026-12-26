//! Opening a browser loads the tools of its mode and says how to work with them.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result, prompt};
use fl_context::wrap_untrusted;
use fl_events::ToolResult;
use fl_ports::{TOOL_SEARCH, ToolContext};
use fl_proto_services::browser_extensions::BrowserMode;
use serde::Deserialize;
use serde_json::{Value, json};

use super::access::openable_url;
use super::page_text::page_text;
use super::result::{tool_result, web};
use super::{Parts, common};
use crate::open::OpenRequest;
use crate::reply::{BrowserReply, OpenedBy};

/// Opening may first download a browser.
pub(super) const LIMIT: Duration = Duration::from_secs(32 * 60);
/// Characters of the first page in browse mode.
const TEXT_PART: usize = 6_000;
/// From here on the tools are for devtools mode alone.
const FIRST_DEVTOOL: &str = "browser_script";

#[derive(Deserialize)]
struct Open {
    mode: BrowserMode,
    url: Option<String>,
    extensions: Option<bool>,
    profile: Option<String>,
}

/// The tools that each mode loads, in their order.
fn tools_of(mode: BrowserMode, all: &[String]) -> Vec<&str> {
    let later = all.iter().map(String::as_str).skip(1);
    match mode {
        BrowserMode::Browse => later.take_while(|name| *name != FIRST_DEVTOOL).collect(),
        BrowserMode::Devtools => later.collect(),
    }
}

pub(super) fn run(
    parts: Arc<Parts>,
    args: Value,
    context: ToolContext,
) -> BoxFuture<'static, Result<ToolResult>> {
    Box::pin(async move {
        let args: Open = fl_base::json::read(args)?;
        let url = match &args.url {
            Some(url) => Some(openable_url(url, &context, None).await?),
            None => None,
        };
        let (service, chat) = (&parts.service, &*context.session_id);
        let request = OpenRequest {
            mode: args.mode,
            url,
            opened_by: OpenedBy::Agent,
            extensions: args.extensions.unwrap_or(true),
            profile: args.profile,
        };
        let opened = service.open(chat, request, &context.signal).await?;
        let reads = args.mode == BrowserMode::Browse;
        let shows = if reads { "read" } else { "look" };
        let page = common::call(&parts, shows, json!({}), &context).await?;
        let text = if reads {
            format!("{}\n\n{}", page.text, page_text(&page, None, 0, TEXT_PART))
        } else {
            page.text.clone()
        };
        let tools = tools_of(args.mode, &parts.names);
        let mut notes = Vec::new();
        if service.first_open(chat, args.mode) {
            let guide = match args.mode {
                BrowserMode::Browse => prompt!("browser/browse.md", trim),
                BrowserMode::Devtools => prompt!("browser/devtools.md", trim),
            };
            notes.push(guide.into_owned());
        }
        let mode = args.mode.as_str();
        notes.push(format!("Tools of {mode} mode: {}.", tools.join(", ")));
        let values = service.privacy.names().await?;
        if !values.is_empty() {
            notes.push(format!(
                "Values of the person you can type without seeing them: {}",
                values.join(" ")
            ));
        }
        notes.extend(opened.notes);
        notes.extend(page.notes.iter().cloned());
        notes.extend(opened.error);
        // Where the protocol expands the loaded tools itself, this is the page it reads.
        let note = wrap_untrusted(&text, &web(&page.url));
        let page = BrowserReply {
            ok: true,
            notes,
            ..page
        };
        Ok(ToolResult {
            data: Some(json!({ "kind": TOOL_SEARCH, "loaded": tools, "note": note })),
            ..tool_result(page, Some(text))
        })
    })
}
