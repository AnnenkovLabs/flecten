//! Files of the project, the terminals of the window and the slash menu.

use std::path::{Path, PathBuf};

use fl_base::Abort;
use fl_workspace::{
    change_workspace_file, inspect_sqlite_file, keep_draft, list_drafts, list_workspace_files,
    preview_file, pull_request_context, replace_workspace, save_project_file, search_workspace,
    workspace_git,
};
use serde_json::{Value, json};

use super::Commands;

/// Where the unsaved text of the project in `cwd` is kept: in the profile, outside the project.
fn drafts_folder(cwd: &Path) -> PathBuf {
    // The browser keeps its folder in the profile, or in `~/.flecten` without one.
    let profile = fl_ports::browser_folder();
    let project = fl_base::hash::sha256_hex(cwd.as_os_str().as_encoded_bytes());
    profile.with_file_name("drafts").join(project)
}

pub(super) fn add(commands: &mut Commands) {
    commands.on("context.pull-request", |rt, input| async move {
        let url = input.required("url")?.to_owned();
        let cwd = rt.app.cwd().to_owned();
        let context = pull_request_context(url, cwd, Abort::new()).await?;
        Ok(json!({ "contextReference": context }))
    });
    commands.on("files.list", |rt, _| async move {
        let files = list_workspace_files(rt.app.cwd().to_owned()).await?;
        Ok(serde_json::to_value(files)?)
    });
    commands.on("files.read", |rt, input| async move {
        let path = input.required("path")?.to_owned();
        let file = preview_file(rt.app.cwd().to_owned(), path).await?;
        Ok(json!({ "file": file }))
    });
    commands.on("files.write", |rt, input| async move {
        let file = save_project_file(rt.app.cwd().to_owned(), input.into_value()).await?;
        if let Some(hash) = &file.hash {
            rt.app.state.checkpoints.note_saved(&file.path, hash);
        }
        Ok(json!({ "file": file }))
    });
    commands.on("files.draft", |rt, input| async move {
        keep_draft(drafts_folder(rt.app.cwd()), input.into_value()).await?;
        Ok(json!({}))
    });
    commands.on("files.drafts", |rt, _| async move {
        let drafts = list_drafts(drafts_folder(rt.app.cwd())).await?;
        Ok(json!({ "drafts": drafts }))
    });
    commands.on("files.change", |rt, input| async move {
        change_workspace_file(rt.app.cwd().to_owned(), input.into_value()).await?;
        Ok(json!({}))
    });
    commands.on("files.search", |rt, input| async move {
        let search = search_workspace(rt.app.cwd().to_owned(), input.into_value()).await?;
        Ok(json!({ "search": search }))
    });
    commands.on("files.replace", |rt, input| async move {
        let result = replace_workspace(rt.app.cwd().to_owned(), input.into_value()).await?;
        Ok(json!({ "replacement": result }))
    });
    commands.on("files.sqlite", |rt, input| async move {
        let result = inspect_sqlite_file(rt.app.cwd().to_owned(), input.into_value()).await?;
        Ok(json!({ "sqlite": result }))
    });
    commands.on("files.git", |rt, input| async move {
        let result = workspace_git(rt.app.cwd().to_owned(), input.into_value()).await?;
        Ok(json!({ "git": result }))
    });
    commands.on("ide.terminal", |rt, input| async move {
        let is_silent = input.get("noReply") == Some(&Value::Bool(true));
        let terminal = rt.app.terminal().command(input.into_value()).await?;
        Ok(if is_silent {
            Value::Null
        } else {
            json!({ "terminal": terminal })
        })
    });
    commands.on("commands.list", |rt, _| async move {
        rt.app.refresh(false, None).await?;
        let list = rt.app.state.commands.list().await;
        Ok(json!({ "commands": list }))
    });
}
