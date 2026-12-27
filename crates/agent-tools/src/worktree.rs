//! Git worktrees of the chat, through the `sandboxes.*` commands.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use fl_base::Result;
use fl_exec::sandbox::{SandboxRecord, WorktreeStatus, comparable, list_checkouts, locate_repo};
use fl_ports::{Tool, ToolRisk};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_tool::{fail, ok, tool};
use crate::host::AgentHost;

/// Checking out a large repository and running its setup commands takes a while.
const LONG: Duration = Duration::from_secs(35 * 60);

/// A sandbox as `sandboxes.list` gives it.
#[derive(Deserialize)]
pub(crate) struct Sandbox {
    #[serde(flatten)]
    pub(crate) record: SandboxRecord,
    pub(crate) status: Option<WorktreeStatus>,
}

pub(crate) async fn sandboxes(host: &AgentHost) -> Result<Vec<Sandbox>> {
    host.read("sandboxes.list", Value::Null, "sandboxes").await
}

#[derive(Deserialize)]
struct Moved {
    sandbox: SandboxRecord,
    when: String,
    previous: Option<String>,
}

async fn moved(host: &AgentHost, command: &str, args: Value) -> Result<Moved> {
    let reply = host.call(command, args).await?;
    fl_base::json::from_value(Value::Object(reply))
        .map_err(|error| fl_base::Error::internal(format!("{command}: {error}")))
}

fn takes_effect(when: &str) -> &'static str {
    if when == "now" {
        "The chat works there from now on."
    } else {
        "The move takes effect when your turn ends: end it now with one short sentence. You continue in that folder by yourself, and until then changes are refused."
    }
}

fn discard_risk(discards: bool) -> Option<ToolRisk> {
    discards.then(|| ToolRisk {
        label: "Discard work".to_owned(),
        detail: "Uncommitted files and unmerged commits of the copy are deleted for good."
            .to_owned(),
    })
}

fn entry(item: &Sandbox, chat: &str) -> String {
    let record = &item.record;
    let work = item.status.map_or_else(
        || "folder is gone".to_owned(),
        |status| {
            let work = format!("{} uncommitted, {} commit(s)", status.dirty, status.commits);
            match status.ignored {
                0 => work,
                ignored => format!("{work}, {ignored} written file(s) that git ignores"),
            }
        },
    );
    let owner = if record.owner.session_id.as_deref() == Some(chat) {
        "this chat"
    } else {
        record.owner.kind.as_str()
    };
    let label = if record.owner.label.is_empty() {
        String::new()
    } else {
        format!(" \"{}\"", record.owner.label)
    };
    let external = if record.external {
        ", made by the user"
    } else {
        ""
    };
    let left_out = match record.left_out {
        0 => String::new(),
        count => {
            format!("\n  {count} file(s) of .worktreeinclude were over the limit and not copied.")
        }
    };
    format!(
        "- id: {}, path: {}, branch: {}, owner: {owner}{label}, work: {work}{external}{left_out}",
        record.id, record.path, record.branch
    )
}

#[derive(Deserialize)]
struct Enter {
    name: Option<String>,
    path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Leave {
    action: String,
    discard_changes: Option<bool>,
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remove {
    id: String,
    discard_changes: Option<bool>,
}

#[derive(Deserialize)]
struct Applied {
    applied: bool,
    #[serde(default)]
    files: u64,
    reason: Option<String>,
    detail: Option<String>,
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/worktree_enter.json"), |host, args: Enter, context| async move {
            if args.name.is_some() && args.path.is_some() {
                return fail("Give name or path, not both.");
            }
            let mut fields = json!({"sessionId": context.owner_session()});
            if let Some(name) = &args.name {
                fields["name"] = name.as_str().into();
            }
            if let Some(path) = &args.path {
                fields["path"] = path.as_str().into();
            }
            let reply = moved(&host, "sandboxes.enter", fields).await?;
            let mut lines = vec![format!(
                "This chat moves to {}, branch {}.",
                reply.sandbox.path, reply.sandbox.branch
            )];
            if args.path.is_none() {
                lines.push("Uncommitted work of the project folder does not come along.".to_owned());
            }
            if let Some(previous) = reply.previous.filter(|previous| !previous.is_empty()) {
                lines.push(format!("The copy at {previous} stays."));
            }
            lines.push(takes_effect(&reply.when).to_owned());
            ok(lines.join("\n"))
        })?
        .writes()
        .limit(LONG)
        .trim(&["name"])
        .shared(),
        tool(host, fl_base::schema!("tools/worktree_leave.json"), |host, args: Leave, context| async move {
            let mut fields = json!({"sessionId": context.owner_session(), "action": args.action});
            if let Some(discard) = args.discard_changes {
                fields["discardChanges"] = discard.into();
            }
            let reply = moved(&host, "sandboxes.leave", fields).await?;
            let fate = if args.action == "remove" {
                "The copy is removed.".to_owned()
            } else {
                format!(
                    "The copy stays at {}, branch {}.",
                    reply.sandbox.path, reply.sandbox.branch
                )
            };
            ok(format!(
                "This chat goes back to the project folder. {fate}\n{}",
                takes_effect(&reply.when)
            ))
        })?
        .writes()
        .limit(LONG)
        .risky(|args| discard_risk(args["action"] == "remove" && args["discardChanges"] == true))
        .shared(),
        tool(host, fl_base::schema!("tools/worktree_list.json"), |host, _: Nothing, context| async move {
            let known = sandboxes(&host).await?;
            let folders: HashSet<_> = known
                .iter()
                .map(|item| comparable(item.record.path.as_ref()))
                .collect();
            let repo = locate_repo(&context.cwd).await?.repo;
            let checkouts = list_checkouts(&repo.top).await;
            let own: Vec<_> = checkouts
                .iter()
                .skip(1)
                .filter(|item| !folders.contains(&comparable(&item.path)))
                .map(|item| {
                    let branch = item.branch.as_deref().unwrap_or("detached");
                    format!("- path: {}, branch: {branch}", item.path.display())
                })
                .collect();
            let main = checkouts.first().map_or(repo.top.as_path(), |item| item.path.as_path());
            let mut lines = vec![format!("Project folder: {}", main.display())];
            if known.is_empty() {
                lines.extend([String::new(), "No copies.".to_owned()]);
            } else {
                lines.extend([String::new(), "Copies:".to_owned()]);
                lines.extend(known.iter().map(|item| entry(item, context.owner_session())));
            }
            if !own.is_empty() {
                lines.push(String::new());
                lines.push("Other worktrees of the user (enter by path):".to_owned());
                lines.extend(own);
            }
            ok(lines.join("\n"))
        })?
        .reads()
        .shared(),
        tool(host, fl_base::schema!("tools/worktree_apply.json"), |host, args: Id, context| async move {
            let fields = json!({"id": args.id, "by": context.owner_session()});
            let apply: Applied = host.read("sandboxes.apply", fields, "apply").await?;
            if apply.applied {
                return ok(format!(
                    "{} file(s) are now uncommitted changes of the project folder.",
                    apply.files
                ));
            }
            if apply.reason.as_deref() == Some("no_changes") {
                return ok("The copy has no changes to bring over.");
            }
            fail(format!(
                "The changes do not fit the project folder, so nothing was changed. Resolve it in the copy first.\n{}",
                apply.detail.unwrap_or_default()
            ))
        })?
        .writes()
        .limit(LONG)
        .shared(),
        tool(host, fl_base::schema!("tools/worktree_remove.json"), |host, args: Remove, context| async move {
            let fields = json!({
                "id": args.id,
                "force": args.discard_changes == Some(true),
                "by": context.owner_session(),
            });
            host.call("sandboxes.remove", fields).await?;
            ok(format!("Removed {}.", args.id))
        })?
        .writes()
        .risky(|args| discard_risk(args["discardChanges"] == true))
        .shared(),
    ])
}
