//! Sandboxes of the project: a chat that works in its own worktree, what exists, bringing the work
//! of one into the checkout, and removing one.

use std::sync::Arc;

use fl_base::{Error, Result, utf16};
use fl_config::load_config;
use fl_exec::sandbox::{
    NewSandbox, PORT_BLOCK, SandboxManager, SandboxManagerOptions, SandboxOwner, SandboxOwnerKind,
    SandboxRecord, SandboxState, SandboxView, describe_work, sandbox_patch,
};
use fl_ports::CommandInput;
use serde_json::{Value, json};

use super::sandbox_move::{Arrival, move_chat, nothing_runs};
use super::{Commands, Runtime};
use crate::service::AppService;

const LABEL_LIMIT: usize = 200;

fn moved_notice(record: &SandboxRecord) -> String {
    format!(
        "You now work in {}, an isolated git worktree on branch {}. Uncommitted changes of the \
         project folder are not here. Ports {}-{} are reserved for you. Paths are relative to this \
         folder. Continue the task.",
        record.path,
        record.branch,
        record.port,
        record.port + PORT_BLOCK - 1
    )
}

fn manager(app: &AppService) -> SandboxManager {
    SandboxManager::new(SandboxManagerOptions {
        project: app.cwd().to_owned(),
        root: None,
        ports: None,
        trusted: None,
    })
}

/// A manager that may make sandboxes, with the settings as they are on disk now.
async fn configured(app: &AppService) -> Result<SandboxManager> {
    let config = load_config(app.cwd(), None).await?;
    let state = app.state.clone();
    Ok(SandboxManager::new(SandboxManagerOptions {
        project: app.cwd().to_owned(),
        root: config.sandboxes.and_then(|s| s.root).map(Into::into),
        ports: None,
        trusted: Some(Arc::new(move || state.trusted())),
    }))
}

fn chat(session_id: &str, label: Option<&Value>) -> SandboxOwner {
    let label = label.and_then(Value::as_str).unwrap_or_default();
    SandboxOwner {
        kind: SandboxOwnerKind::Chat,
        label: utf16::head(label, LABEL_LIMIT).to_owned(),
        session_id: Some(session_id.to_owned()),
    }
}

fn new_sandbox(owner: SandboxOwner, base: Option<String>) -> NewSandbox {
    NewSandbox {
        owner,
        base,
        id: None,
        branch: None,
        keep_branch: false,
        config: Vec::new(),
    }
}

async fn find(manager: &SandboxManager, id: &str) -> Option<SandboxView> {
    let list = manager.list().await;
    list.into_iter().find(|item| item.record.id == id)
}

/// An agent removes or applies only what nobody else is working in.
async fn assert_free(
    app: &AppService,
    manager: &SandboxManager,
    id: &str,
    by: &str,
) -> Result<Option<SandboxRecord>> {
    let Some(SandboxView { record, .. }) = find(manager, id).await else {
        return Ok(None);
    };
    if record.owner.kind == SandboxOwnerKind::Subagent && record.state == SandboxState::Active {
        return Err(Error::invalid(format!("A subagent still works in {id}.")));
    }
    let holder = record.owner.session_id.as_deref();
    if holder.is_some_and(|holder| holder != by && app.pool.busy(holder)) {
        return Err(Error::invalid(format!(
            "The chat that works in {id} is running. Wait until it stops."
        )));
    }
    Ok(Some(record))
}

/// Refuses to drop work that exists nowhere else, and names it.
async fn assert_nothing_lost(manager: &SandboxManager, record: &SandboxRecord) -> Result<()> {
    if manager.removable(&record.id).await? {
        return Ok(());
    }
    Err(Error::invalid(format!(
        "{} holds work that is nowhere else, so it was not removed. Bring it over with \
         worktree_apply, keep it, or set discardChanges to delete it for good.\n{}",
        record.path,
        describe_work(&record.tree()).await?
    )))
}

async fn enter(rt: Arc<Runtime>, input: CommandInput) -> Result<Value> {
    let app = &rt.app;
    let session_id = input.required("sessionId")?;
    if let Some(home) = &app.lines {
        home.runtime.by_session(Some(session_id))?;
        return Err(Error::invalid("A Lines chat stays in the project folder."));
    }
    nothing_runs(app, session_id)?;
    let manager = configured(app).await?;
    let owner = chat(session_id, input.get("name"));
    let previous = manager.release(session_id)?;
    let taken = match input.get("path").and_then(Value::as_str) {
        Some(path) => manager.adopt(owner, path).await,
        None => manager
            .create(new_sandbox(owner, None))
            .await
            .map(|created| created.record),
    };
    let sandbox = match taken {
        Ok(sandbox) => sandbox,
        Err(error) => {
            // The record that was let go names no chat any more.
            if let Some(previous) = previous {
                let owner = SandboxOwner {
                    session_id: Some(session_id.to_owned()),
                    ..previous.owner
                };
                manager.adopt(owner, &previous.path).await?;
            }
            return Err(error);
        }
    };
    let arrival = Arrival {
        notice: moved_notice(&sandbox),
        folder: sandbox.path.clone().into(),
    };
    let arrive = Box::pin(async move { Ok(arrival) });
    let when = move_chat(app.clone(), session_id.to_owned(), arrive).await?;
    let mut reply = json!({ "sandbox": sandbox, "when": when });
    if let Some(previous) = previous {
        reply["previous"] = previous.path.into();
    }
    Ok(reply)
}

async fn leave(rt: Arc<Runtime>, input: CommandInput) -> Result<Value> {
    let app = rt.app.clone();
    let session_id = input.required("sessionId")?;
    let is_removed = input.get("action").and_then(Value::as_str) == Some("remove");
    let force = input.flag("discardChanges")?;
    nothing_runs(&app, session_id)?;
    let manager = configured(&app).await?;
    let sandbox = manager
        .for_session(session_id)
        .ok_or_else(|| Error::invalid("This chat already works in the project folder."))?;
    if is_removed && sandbox.external {
        return Err(Error::invalid(format!(
            "{} is your own worktree: leave it with action keep.",
            sandbox.path
        )));
    }
    if is_removed && !force {
        assert_nothing_lost(&manager, &sandbox).await?;
    }
    manager.release(session_id)?;
    let arrive = {
        let (app, sandbox) = (app.clone(), sandbox.clone());
        Box::pin(async move {
            let project = app.cwd().to_owned();
            let rest = if is_removed {
                app.sandboxes.settle(&project, &sandbox.id).await;
                manager.remove(&sandbox.id, force).await?;
                ", and the worktree is removed".to_owned()
            } else {
                format!(
                    "; the worktree stays at {} on branch {}",
                    sandbox.path, sandbox.branch
                )
            };
            let notice = format!(
                "You now work in the project folder {} again{rest}. Paths are relative to this \
                 folder. Continue the task.",
                project.display()
            );
            Ok(Arrival {
                notice,
                folder: project,
            })
        })
    };
    let when = move_chat(app, session_id.to_owned(), arrive).await?;
    Ok(json!({ "sandbox": sandbox, "when": when, "removed": is_removed }))
}

async fn apply(rt: Arc<Runtime>, input: CommandInput) -> Result<Value> {
    let manager = manager(&rt.app);
    let id = input.required("id")?;
    if let Some(by) = input.get("by").and_then(Value::as_str) {
        assert_free(&rt.app, &manager, id, by).await?;
    }
    let mut apply = serde_json::to_value(manager.apply(id).await?)?;
    let wants_patch = input.get("includePatch") == Some(&Value::Bool(true));
    if wants_patch
        && apply["applied"] == true
        && let Some(SandboxView { record, .. }) = find(&manager, id).await
    {
        let patch = sandbox_patch(&record.tree()).await?;
        apply["repo"] = record.repo.into();
        apply["patch"] = String::from_utf8_lossy(&patch).into();
    }
    Ok(json!({ "apply": apply }))
}

async fn remove(rt: Arc<Runtime>, input: CommandInput) -> Result<Value> {
    let app = &rt.app;
    let id = input.required("id")?;
    let manager = manager(app);
    let force = input.flag("force")?;
    if let Some(by) = input.get("by").and_then(Value::as_str)
        && let Some(record) = assert_free(app, &manager, id, by).await?
    {
        if record.owner.session_id.as_deref() == Some(by) {
            return Err(Error::invalid("This chat works in it: use worktree_leave."));
        }
        if !force {
            assert_nothing_lost(&manager, &record).await?;
        }
    }
    app.sandboxes.settle(app.cwd(), id).await;
    manager.remove(id, force).await?;
    Ok(json!({ "removed": true }))
}

pub(super) fn add(commands: &mut Commands) {
    commands.on("sandboxes.create", |rt, input| async move {
        // The chat does not exist yet: its first run with this id starts it in the sandbox.
        let session_id = format!("s_{}", fl_base::hash::uuid());
        let base = input.get("base").and_then(Value::as_str);
        let base = base.filter(|base| !base.is_empty()).map(str::to_owned);
        let owner = chat(&session_id, input.get("label"));
        let manager = configured(&rt.app).await?;
        let sandbox = manager.create(new_sandbox(owner, base)).await?;
        Ok(json!({ "sandbox": sandbox, "sessionId": session_id }))
    });
    commands.on("sandboxes.enter", enter);
    commands.on("sandboxes.leave", leave);
    commands.on("sandboxes.list", |rt, _| async move {
        let manager = manager(&rt.app);
        manager.reconcile().await?;
        Ok(json!({ "sandboxes": manager.list().await }))
    });
    commands.on("sandboxes.apply", apply);
    commands.on("sandboxes.remove", remove);
}
