//! Times when a chat may not change anything: while its plan is made, and before it moves.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use fl_base::json::JsonObject;
use fl_base::prompt;
use fl_events::approval::{PermissionAction, PermissionRequest};
use fl_events::event::{Event, EventKind};
use serde_json::Value;

use crate::is_read_only_command;

/// Why a chat is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// A plan is being made.
    Plan,
    /// The chat changes its folder when its turn ends.
    Move,
}

/// What the delegating tool may still do while a plan is made: the Worker explores under the same
/// hold.
const DELEGATION: [&str; 6] = ["start", "steer", "stop", "kill", "resume", "restart"];

#[derive(Default)]
struct Chat {
    plan: bool,
    moving: bool,
    /// The approved plan the chat carries out, so that compaction can carry it along.
    approved: Option<String>,
}

/// Chat ids are unique, and Worker and subagents ask under the id of their chat.
static CHATS: LazyLock<Mutex<HashMap<String, Chat>>> = LazyLock::new(Mutex::default);

fn chats() -> MutexGuard<'static, HashMap<String, Chat>> {
    CHATS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Holds a chat, or lets it go.
pub fn set_hold(session_id: &str, hold: Hold, on: bool) {
    change(session_id, &|chat| match hold {
        Hold::Plan => chat.plan = on,
        Hold::Move => chat.moving = on,
    });
}

pub fn is_held(session_id: &str, hold: Hold) -> bool {
    chats().get(session_id).is_some_and(|chat| match hold {
        Hold::Plan => chat.plan,
        Hold::Move => chat.moving,
    })
}

/// Remembers the file of the approved plan a chat carries out; nothing or an empty path ends it.
pub fn set_approved_plan(session_id: &str, path: Option<&str>) {
    let path = path.filter(|path| !path.is_empty());
    change(session_id, &|chat| chat.approved = path.map(str::to_owned));
}

pub fn approved_plan(session_id: &str) -> Option<String> {
    chats().get(session_id)?.approved.clone()
}

/// The last word of the stored journal wins, so plan mode survives restarts and compaction.
pub fn restore_plan_hold(session_id: &str, events: &[Event]) {
    let last = events.iter().rev().find_map(|event| match &event.kind {
        EventKind::PlanChanged { active, approved } => Some((*active, approved.as_deref())),
        _ => None,
    });
    let (active, approved) = last.unwrap_or_default();
    set_hold(session_id, Hold::Plan, active);
    set_approved_plan(session_id, approved);
}

fn change(session_id: &str, change: &dyn Fn(&mut Chat)) {
    let mut chats = chats();
    let chat = chats.entry(session_id.to_owned()).or_default();
    change(chat);
    if !chat.plan && !chat.moving && chat.approved.is_none() {
        chats.remove(session_id);
    }
}

/// Why a held chat may not do this, before any permission rule is asked.
pub fn hold_refusal(request: &PermissionRequest) -> Option<String> {
    let session_id = request.session_id.as_deref()?;
    let (plan, moving) = chats()
        .get(session_id)
        .map(|chat| (chat.plan, chat.moving))?;
    let is_change = matches!(
        request.action,
        PermissionAction::Write | PermissionAction::Shell
    );
    if moving && is_change {
        return Some(prompt!("agent-tools/moving_refusal.md", trim).into_owned());
    }
    let is_refused = match request.action {
        PermissionAction::Mcp => !request.says_read_only,
        PermissionAction::Write | PermissionAction::Shell => !delegates(request) && !reads(request),
        _ => false,
    };
    (plan && is_refused).then(|| prompt!("agent-tools/plan_refusal.md", trim).into_owned())
}

fn delegates(request: &PermissionRequest) -> bool {
    let operation = request
        .args
        .as_ref()
        .and_then(|args| args.get("operation")?.as_str());
    request.tool == "worker" && operation.is_some_and(|name| DELEGATION.contains(&name))
}

fn reads(request: &PermissionRequest) -> bool {
    let Some(args) = request.args.as_ref().filter(|_| request.tool == "bash") else {
        return false;
    };
    let is_run = args.get("op").is_none_or(|op| op == "run");
    let is_plain = args.get("interactive") != Some(&Value::Bool(true))
        && !is_set(args, "remote")
        && !is_set(args, "expectedOutputs");
    let command = args.get("command").and_then(Value::as_str);
    is_run && is_plain && command.is_some_and(is_read_only_command)
}

fn is_set(args: &JsonObject, name: &str) -> bool {
    !matches!(
        args.get(name),
        None | Some(Value::Null | Value::Bool(false))
    )
}
