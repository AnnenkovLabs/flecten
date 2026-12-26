//! Branches, commits and pull requests of the folders the chats work in.

use fl_base::{Error, Result};
use fl_ports::{CommandInput, PullInvolvement, PullListState};
use fl_proto_services::git::{GitAction, GitRun, PullAct};
use fl_workspace::{GitService, PullService};
use serde_json::json;

use super::{Commands, Runtime, field, read};

const ACTION_MAX: usize = 64;

fn git(rt: &Runtime) -> Result<&GitService> {
    let source = rt.app.source.as_ref();
    let source =
        source.ok_or_else(|| Error::invalid("Git actions are unavailable in this runtime."))?;
    Ok(&source.git)
}

fn pulls(rt: &Runtime) -> Result<&PullService> {
    let source = rt.app.source.as_ref();
    let source = source
        .ok_or_else(|| Error::invalid("GitHub pull requests are unavailable in this runtime."))?;
    Ok(&source.pulls)
}

/// The chat whose folder is meant; none for the project folder.
fn chat(input: &CommandInput) -> Result<Option<String>> {
    let chat: Option<String> = field(input, "sessionId")?;
    match chat {
        Some(chat) if chat.is_empty() => Err(Error::invalid("sessionId is invalid")),
        chat => Ok(chat),
    }
}

fn required_chat(input: &CommandInput) -> Result<String> {
    chat(input)?.ok_or_else(|| Error::invalid("sessionId is required"))
}

fn number(input: &CommandInput) -> Result<u64> {
    let number: Option<u64> = field(input, "number")?;
    let number = number.filter(|number| *number > 0);
    number.ok_or_else(|| Error::invalid("number must be a positive integer"))
}

fn required_flag(input: &CommandInput, key: &str) -> Result<bool> {
    let flag: Option<bool> = field(input, key)?;
    flag.ok_or_else(|| Error::invalid(format!("{key} is required")))
}

pub(super) fn add(commands: &mut Commands) {
    commands.on("git.status", |rt, input| async move {
        let fetch = field(&input, "fetch")?.unwrap_or_default();
        let status = git(&rt)?.status(chat(&input)?, fetch).await?;
        Ok(json!({ "gitStatus": status }))
    });
    commands.on("git.run", |rt, input| async move {
        // A tagged type loses the path of a fault, and this is the field with a choice.
        let _: Option<GitAction> = field(&input, "action")?;
        let request: GitRun = read(input.into_value())?;
        Ok(json!({ "gitResult": git(&rt)?.run(request).await? }))
    });
    commands.on("git.cancel", |rt, input| async move {
        let id = input.required("actionId")?;
        if fl_base::utf16::len(id) > ACTION_MAX {
            return Err(Error::invalid("actionId is invalid"));
        }
        git(&rt)?.cancel(id);
        Ok(json!({}))
    });
    commands.on("git.branches", |rt, input| async move {
        Ok(json!({ "branches": git(&rt)?.branches(chat(&input)?).await? }))
    });
    commands.on("git.switch", |rt, input| async move {
        let branch = input.required("branch")?.to_owned();
        let create = field(&input, "create")?.unwrap_or_default();
        let status = git(&rt)?.switch(chat(&input)?, branch, create).await?;
        Ok(json!({ "gitStatus": status }))
    });
    pull_requests(commands);
}

fn pull_requests(commands: &mut Commands) {
    commands.on("pulls.links", |rt, _| async move {
        Ok(json!({ "pullLinks": pulls(&rt)?.links().await? }))
    });
    commands.on("pulls.list", |rt, input| async move {
        let state: Option<PullListState> = field(&input, "state")?;
        let involvement: Option<PullInvolvement> = field(&input, "involvement")?;
        let query: Option<String> = field(&input, "query")?;
        let state = state.unwrap_or(PullListState::Open);
        let list = pulls(&rt)?.list_pulls(chat(&input)?, state, involvement, query);
        Ok(json!({ "pulls": list.await? }))
    });
    commands.on("pulls.get", |rt, input| async move {
        let detail = pulls(&rt)?.get(number(&input)?, chat(&input)?).await?;
        Ok(json!({ "pullDetail": detail }))
    });
    commands.on("pulls.act", |rt, input| async move {
        let act = PullAct::parse(input.into_value())?;
        Ok(json!({ "pullDetail": pulls(&rt)?.act_on(act).await? }))
    });
    commands.on("pulls.link", |rt, input| async move {
        let (chat, number) = (required_chat(&input)?, number(&input)?);
        let links = pulls(&rt)?.link_number(chat, number).await?;
        Ok(json!({ "pullLinks": links }))
    });
    commands.on("pulls.unlink", |rt, input| async move {
        let (chat, number) = (required_chat(&input)?, number(&input)?);
        Ok(json!({ "pullLinks": pulls(&rt)?.unlink(chat, number).await? }))
    });
    commands.on("pulls.watch", |rt, input| async move {
        let (chat, number) = (required_chat(&input)?, number(&input)?);
        let watching = required_flag(&input, "watching")?;
        let links = pulls(&rt)?.watch(chat, number, watching).await?;
        Ok(json!({ "pullLinks": links }))
    });
    commands.on("pulls.checkout", |rt, input| async move {
        let worktree = required_flag(&input, "worktree")?;
        let (number, chat) = (number(&input)?, chat(&input)?);
        pulls(&rt)?.checkout(number, chat, worktree).await
    });
}
