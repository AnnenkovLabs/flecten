//! The tools both modes have. They wait until `browser_open` loads them.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::read as read_args;
use fl_base::{BoxFuture, Error, Result};
use fl_events::ToolResult;
use fl_ports::ToolContext;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::watch;

use super::access::{openable_url, readable_file};
use super::approve::approve;
use super::page_text::{PART, page_text};
use super::result::{download_folder, tool_result, with_picture};
use super::{Parts, alive};
use crate::logins::AskedLogin;
use crate::reply::BrowserReply;
use crate::service::CallOptions;

/// How long the page may work on one call. Waiting for the person does not count.
const PAGE_WORK: Duration = Duration::from_secs(5 * 60);

type Outcome = BoxFuture<'static, Result<ToolResult>>;

/// Runs one of the tools of the page; a saved login is used only after the person agrees.
pub(super) async fn call(
    parts: &Parts,
    name: &str,
    args: Value,
    context: &ToolContext,
) -> Result<BrowserReply> {
    let asking = context.clone();
    // The time of the page starts anew after each wait for the person.
    let (waited, answered) = watch::channel(());
    let waited = Arc::new(waited);
    let (alive, beat) = (alive(context), Arc::clone(&waited));
    let options = CallOptions {
        folder: download_folder(context).await?,
        alive: Some(Arc::new(move || {
            alive();
            beat.send_replace(());
        })),
        approve: Some(Arc::new(move |AskedLogin { site, username }| {
            let context = asking.clone();
            let name = if username.is_empty() {
                "the saved account"
            } else {
                &username
            };
            let target = format!("{name} on {site}");
            let waited = Arc::clone(&waited);
            Box::pin(async move {
                let beats = async {
                    loop {
                        waited.send_replace(());
                        tokio::time::sleep(PAGE_WORK / 5).await;
                    }
                };
                tokio::select! {
                    answer = approve(&context, "browser_login", target, Vec::new()) => answer,
                    () = beats => unreachable!("the beats go on until the person answers"),
                }
            })
        })),
    };
    let signal = context.signal.child();
    let done = parts
        .service
        .call(&context.session_id, name, args, &signal, options);
    tokio::select! {
        reply = done => reply,
        () = silent(answered) => {
            signal.cancel();
            Err(Error::invalid(
                "The page did not answer for 5 minutes: a script on it may never end. Close the tab with browser_tabs, or open another address.",
            ))
        }
    }
}

/// Ends when nothing has shown for the whole time that the call waits for the person.
async fn silent(mut answered: watch::Receiver<()>) {
    while let Ok(beat) = tokio::time::timeout(PAGE_WORK, answered.changed()).await {
        // The call has let go of the sender: only its own end is left to wait for.
        if beat.is_err() {
            tokio::time::sleep(PAGE_WORK).await;
            return;
        }
    }
}

/// Links of a page are told without its site, so an address may start with a slash.
async fn address(parts: &Parts, input: &str, context: &ToolContext) -> Result<String> {
    let page = parts.service.view(&context.session_id);
    let page = page.and_then(|view| view.url);
    openable_url(input, context, page.as_deref()).await
}

/// Puts the address to open in place of the one the model gave.
async fn with_address(parts: &Parts, mut args: Value, context: &ToolContext) -> Result<Value> {
    if let Some(url) = args.get("url").and_then(Value::as_str) {
        args["url"] = address(parts, url, context).await?.into();
    }
    Ok(args)
}

pub(super) fn go(parts: Arc<Parts>, args: Value, context: ToolContext) -> Outcome {
    Box::pin(async move {
        let args = with_address(&parts, args, &context).await?;
        let reply = call(&parts, "go", args, &context).await?;
        Ok(tool_result(reply, None))
    })
}

pub(super) fn look(parts: Arc<Parts>, args: Value, context: ToolContext) -> Outcome {
    Box::pin(async move {
        let reply = call(&parts, "look", args, &context).await?;
        Ok(tool_result(reply, None))
    })
}

#[derive(Deserialize)]
struct Read {
    find: Option<String>,
    #[serde(rename = "ref")]
    ref_: Option<String>,
    #[serde(default)]
    from: usize,
}

pub(super) fn read(parts: Arc<Parts>, args: Value, context: ToolContext) -> Outcome {
    Box::pin(async move {
        let args: Read = read_args(args)?;
        let mut asked = json!({ "whole": args.find.is_some() });
        if let Some(ref_) = args.ref_ {
            asked["ref"] = ref_.into();
        }
        let reply = call(&parts, "read", asked, &context).await?;
        let text = reply.ok.then(|| {
            let page = page_text(&reply, args.find.as_deref(), args.from, PART);
            format!("{}\n\n{page}", reply.text)
        });
        Ok(tool_result(reply, text))
    })
}

pub(super) fn act(parts: Arc<Parts>, mut args: Value, context: ToolContext) -> Outcome {
    Box::pin(async move {
        let steps = args.get_mut("steps").and_then(Value::as_array_mut);
        for step in steps.into_iter().flatten() {
            let paths = step.get_mut("paths").and_then(Value::as_array_mut);
            for path in paths.into_iter().flatten() {
                let given = path.as_str().unwrap_or_default().to_owned();
                *path = json!(readable_file(&given, &context).await?);
            }
        }
        let reply = call(&parts, "act", args, &context).await?;
        Ok(tool_result(reply, None))
    })
}

pub(super) fn tabs(parts: Arc<Parts>, args: Value, context: ToolContext) -> Outcome {
    Box::pin(async move {
        let args = with_address(&parts, args, &context).await?;
        let reply = call(&parts, "tabs", args, &context).await?;
        Ok(tool_result(reply, None))
    })
}

pub(super) fn shot(parts: Arc<Parts>, args: Value, context: ToolContext) -> Outcome {
    Box::pin(async move {
        let mut reply = call(&parts, "shot", args, &context).await?;
        let picture = std::mem::take(&mut reply.images).into_iter().next();
        let result = tool_result(reply, None);
        match picture {
            Some(picture) => with_picture(result, picture.bytes, context).await,
            None => Ok(result),
        }
    })
}

pub(super) fn login(parts: Arc<Parts>, args: Value, context: ToolContext) -> Outcome {
    Box::pin(async move {
        let reply = call(&parts, "login", args, &context).await?;
        Ok(tool_result(reply, None))
    })
}

pub(super) fn close(parts: Arc<Parts>, _args: Value, context: ToolContext) -> Outcome {
    Box::pin(async move {
        context.signal.check()?;
        let reply = parts.service.close_reply(&context.session_id).await;
        Ok(tool_result(reply, None))
    })
}
