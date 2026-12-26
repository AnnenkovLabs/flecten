//! The extensions of this person, for the model: installing and removing ask the person.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_browser_extensions::{Choice, Extensions, Source, parse_source, permission_words};
use fl_events::ToolResult;
use fl_events::approval::PermissionRisk;
use fl_ports::ToolContext;
use fl_proto::str_enum;
use fl_proto_services::browser_extensions::{BrowserMode, ExtensionBuild, ExtensionSource};
use serde::Deserialize;
use serde_json::{Value, json};

use super::access::readable_file;
use super::approve::approve;
use super::extension_words::{choices, outcome, permissions_by_browser, row};
use super::result::tool_result;
use super::{Parts, common};
use crate::reply::Status;

str_enum!(Operation {
    List = "list", Install = "install", Open = "open", Reload = "reload", Remove = "remove",
});
str_enum!(Browsers { Both = "both", Chrome = "chrome", Firefox = "firefox" });
str_enum!(ExtensionPage { Popup = "popup", Options = "options" });

#[derive(Deserialize)]
struct Args {
    operation: Operation,
    from: Option<String>,
    id: Option<String>,
    page: Option<ExtensionPage>,
    browsers: Option<Browsers>,
    other: Option<String>,
}

async fn ask(context: &ToolContext, label: String, target: &str, detail: String) -> Result<()> {
    let risk = PermissionRisk {
        id: "browser-extension".into(),
        label,
        detail: if detail.is_empty() {
            "It asks for no permissions.".into()
        } else {
            detail
        },
    };
    approve(context, "browser_extensions", target.to_owned(), vec![risk]).await
}

/// A folder is read like any file of the project: relative to it, and only where allowed.
async fn located(from: &str, context: &ToolContext) -> Result<String> {
    if !matches!(parse_source(from)?, Source::Folder { .. }) {
        return Ok(from.to_owned());
    }
    let path = readable_file(fl_base::strings::trim(from), context).await?;
    Ok(path.to_string_lossy().into_owned())
}

async fn install(
    extensions: &Extensions,
    from: &str,
    browsers: Browsers,
    other: Option<String>,
    context: &ToolContext,
) -> Result<String> {
    let modes = match browsers {
        Browsers::Chrome => vec![BrowserMode::Devtools],
        Browsers::Firefox => vec![BrowserMode::Browse],
        Browsers::Both => vec![BrowserMode::Devtools, BrowserMode::Browse],
    };
    let chosen = other.is_some();
    let other = match other {
        Some(other) if other != "adapt" => Some(located(&other, context).await?),
        other => other,
    };
    let choice = Choice {
        modes: Some(modes),
        other,
    };
    let source = located(from, context).await?;
    let prepared = extensions.prepare(&source, &context.signal, choice).await?;
    let offer = &prepared.offer;
    let half = browsers == Browsers::Both && !chosen && offer.extension.builds.len() == 1;
    if half && (!offer.candidates.is_empty() || offer.adaptable) {
        return Ok(choices(&prepared));
    }
    let label = format!("Install the extension {}", offer.extension.name);
    let may = permissions_by_browser(&offer.extension);
    ask(context, label, from, may).await?;
    let installed = prepared.commit(Some(true)).await?;
    Ok(format!("Installed {}", outcome(&installed)))
}

async fn reload(extensions: &Extensions, id: &str, context: &ToolContext) -> Result<String> {
    let listed = extensions.list()?;
    let known = listed.iter().find(|extension| extension.id == id);
    let folder = |build: &ExtensionBuild| build.source == ExtensionSource::Folder;
    if let Some(known) = known.filter(|known| !known.builds.iter().any(folder)) {
        return Err(Error::invalid(format!(
            "reload is for extensions installed from a folder; {} is not one.",
            known.name
        )));
    }
    let prepared = extensions.prepare_update(id, &context.signal).await?;
    if !prepared.added.is_empty() {
        let name = &prepared.offer.extension.name;
        let label = format!("Reload {name} with new permissions");
        let words = permission_words(&prepared.added).join("; ");
        ask(context, label, id, words).await?;
    }
    let installed = prepared.commit(None).await?;
    Ok(format!(
        "Read again from its folder. {}\nReload open pages to run its new content scripts.",
        outcome(&installed)
    ))
}

async fn remove(extensions: &Extensions, id: &str, context: &ToolContext) -> Result<String> {
    let listed = extensions.list()?;
    let found = listed.iter().find(|extension| extension.id == id);
    let found = found.ok_or_else(|| {
        Error::invalid(format!("No extension {id} is installed. List them first."))
    })?;
    let label = format!("Remove the extension {}", found.name);
    ask(context, label, id, permissions_by_browser(found)).await?;
    extensions.remove(id).await?;
    Ok(format!("Removed {}.", found.name))
}

async fn open(
    parts: &Parts,
    id: &str,
    page: ExtensionPage,
    context: &ToolContext,
) -> Result<ToolResult> {
    let view = parts.service.view(&context.session_id);
    if !view.is_some_and(|view| view.status == Status::Open && view.mode == BrowserMode::Devtools) {
        return Err(Error::invalid(
            "Extension pages open only in devtools mode. Call browser_open with mode \"devtools\" and then open the site there.",
        ));
    }
    let options = page == ExtensionPage::Options;
    let url = parts.service.extensions.page_url(id, options).await?;
    let args = json!({ "operation": "new", "url": url });
    let mut opened = tool_result(common::call(parts, "tabs", args, context).await?, None);
    // What a popup says about the current tab is about itself, which would mislead.
    let page = page.as_str();
    let about = format!(
        "This {page} is open as its own tab: what it says about \"this tab\" or \"this site\" means itself, not the page you came from."
    );
    let notice = opened.notice.take();
    opened.notice = Some(
        notice
            .into_iter()
            .chain([about])
            .collect::<Vec<_>>()
            .join("\n"),
    );
    Ok(opened)
}

pub(super) fn run(
    parts: Arc<Parts>,
    args: Value,
    context: ToolContext,
) -> BoxFuture<'static, Result<ToolResult>> {
    Box::pin(async move {
        let args: Args = fl_base::json::read(args)?;
        let extensions = &parts.service.extensions;
        let operation = args.operation;
        let need = |value: Option<String>, name: &str| {
            let given = value.filter(|value| !value.is_empty());
            given.ok_or_else(|| {
                let operation = operation.as_str();
                Error::invalid(format!("operation \"{operation}\" needs {name}."))
            })
        };
        let text = match operation {
            Operation::List => {
                let all = extensions.list()?;
                if all.is_empty() {
                    "No extensions are installed.".to_owned()
                } else {
                    all.iter().map(row).collect::<Vec<_>>().join("\n")
                }
            }
            Operation::Install => {
                let from = need(args.from, "from")?;
                let browsers = args.browsers.unwrap_or(Browsers::Both);
                install(extensions, &from, browsers, args.other, &context).await?
            }
            Operation::Reload => reload(extensions, &need(args.id, "id")?, &context).await?,
            Operation::Remove => remove(extensions, &need(args.id, "id")?, &context).await?,
            Operation::Open => {
                let page = args.page.unwrap_or(ExtensionPage::Popup);
                return open(&parts, &need(args.id, "id")?, page, &context).await;
            }
        };
        Ok(ToolResult::ok(text))
    })
}
