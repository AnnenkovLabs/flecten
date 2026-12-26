//! The other computers of the user as a leading chat sees them.

use std::path::PathBuf;

use fl_base::json::js_number;
use fl_base::markdown::markdown_value;
use fl_base::{Abort, Error, Result};
use fl_config::{connected_models, find_note, model_notes};
use fl_events::ToolResult;
use fl_proto_services::led::{LedComputer, LedComputers, LedProject, LedRequest, LedSelf};

use super::deps::{ChatDeps, fail};
use super::view::{MODEL_LIMIT, named};

/// The computers, and the repository of this project.
pub(super) struct Listed {
    this: LedSelf,
    pub(super) computers: Vec<LedComputer>,
    pub(super) repository: Option<String>,
}

pub(super) async fn list_computers(deps: &ChatDeps, signal: &Abort) -> Result<Listed> {
    let leader_cwd = deps.cwd.to_string_lossy().into_owned();
    let request = LedRequest::Computers { leader_cwd };
    let (listed, repository) = tokio::join!(
        deps.ask(&request, signal),
        deps.code.repository(deps.cwd.clone())
    );
    let LedComputers { this, computers } = fl_base::json::from_value(listed?)?;
    Ok(Listed {
        this,
        computers,
        repository,
    })
}

/// The computer a person or a model names, by name or id.
pub(super) fn find_computer<'a>(
    computers: &'a [LedComputer],
    wanted: &str,
) -> Result<&'a LedComputer> {
    if let Some(found) = computers.iter().find(|computer| computer.id == wanted) {
        return Ok(found);
    }
    let name = wanted.to_lowercase();
    let mut found = computers
        .iter()
        .filter(|computer| computer.name.to_lowercase() == name);
    let (first, second) = (found.next(), found.next());
    if let (Some(found), None) = (first, second) {
        return Ok(found);
    }
    let names: Vec<String> = computers
        .iter()
        .map(|computer| format!("{} (id: {})", computer.name, computer.id))
        .collect();
    let names = names.join(", ");
    Err(Error::invalid(if first.is_some() {
        format!("Several computers are named {wanted}. Use the id: {names}.")
    } else if names.is_empty() {
        format!("There is no computer {wanted}. No other computers are added.")
    } else {
        format!("There is no computer {wanted}. Added: {names}.")
    }))
}

/// The folder of this project there: the same repository, or the one an earlier start made.
pub(super) fn folder_there(
    computer: &LedComputer,
    repository: Option<&String>,
) -> Option<LedProject> {
    let same =
        |project: &&LedProject| repository.is_some() && project.repository.as_ref() == repository;
    let projects = || computer.projects.iter();
    let trusted = projects().filter(same).find(|project| project.trusted);
    if let Some(found) = trusted.or_else(|| projects().find(same)) {
        return Some(found.clone());
    }
    let made = computer.made.as_ref()?;
    let known = projects().find(|project| project.path == *made).cloned();
    Some(known.unwrap_or_else(|| made_folder(made.clone())))
}

/// A folder made there for a chat of this project.
pub(super) fn made_folder(path: String) -> LedProject {
    LedProject {
        path,
        repository: None,
        trusted: true,
    }
}

fn count(value: Option<f64>) -> String {
    value.map_or_else(|| "unknown".to_owned(), js_number)
}

fn computer_line(computer: &LedComputer, repository: Option<&String>) -> String {
    let state = if computer.online { "online" } else { "offline" };
    let mut parts = vec![format!(
        "- {} (id: {}): {state}",
        markdown_value(&computer.name),
        computer.id
    )];
    if computer.online {
        parts.push(format!("cores free: {}", count(computer.free_cores)));
        parts.push(format!("agents at work: {}", count(computer.running)));
    }
    let project = match folder_there(computer, repository) {
        Some(there) if there.trusted => there.path,
        Some(there) => format!("{} (not trusted there)", there.path),
        None => "not there".to_owned(),
    };
    parts.push(format!("this project: {project}"));
    let models = computer.models.as_ref().map(|models| models.len() as f64);
    parts.push(format!("models: {}", count(models)));
    if computer.online && !computer.able {
        parts.push("its Flecten is too old to lead chats".to_owned());
    }
    parts.join(", ")
}

pub(super) async fn computers_result(deps: &ChatDeps, signal: &Abort) -> Result<ToolResult> {
    let Listed {
        this,
        computers,
        repository,
    } = list_computers(deps, signal).await?;
    let mut lines = vec![
        format!("# Computers ({})", computers.len() + 1),
        format!(
            "- this computer ({}): online, cores free: {}, agents at work: {}, this project: {}, models: {}",
            markdown_value(&this.name),
            count(this.free_cores),
            js_number(this.running),
            deps.cwd.display(),
            connected_models(&(deps.config)()).len(),
        ),
    ];
    lines.extend(
        computers
            .iter()
            .map(|computer| computer_line(computer, repository.as_ref())),
    );
    Ok(ToolResult::ok(lines.join("\n")))
}

pub(super) fn models_there(computer: &LedComputer, query: Option<&str>) -> ToolResult {
    let Some(models) = &computer.models else {
        return fail(format!("{} has not told its models yet.", computer.name));
    };
    let notes = model_notes().unwrap_or_default();
    let line = |address: &String| {
        let model = address
            .split_once('/')
            .map_or(address.as_str(), |(_, model)| model);
        let note = find_note(&notes, model, None).map(|note| note.name.as_str());
        let notes = note.map_or(String::new(), |note| format!(", notes: {note}"));
        named(address, note, query).then(|| format!("- model: {address}{notes}"))
    };
    let found: Vec<String> = models.iter().filter_map(line).collect();
    let mut lines = vec![format!("# Models on {} ({})", computer.name, found.len())];
    lines.extend(found.into_iter().take(MODEL_LIMIT));
    ToolResult::ok(lines.join("\n"))
}

/// The folder whose code a chat works on: its sandbox, or the project.
pub(super) fn folder_of(deps: &ChatDeps, chat: &str) -> PathBuf {
    super::report::sandbox_of(&deps.cwd, chat)
        .map_or_else(|| deps.cwd.clone(), |sandbox| sandbox.path.into())
}
