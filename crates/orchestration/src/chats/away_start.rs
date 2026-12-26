//! Starts a chat on another computer on the code as it is here, uncommitted work included.

use fl_base::env::host_name;
use fl_base::hash::new_id;
use fl_base::{Abort, Error, Result, utf16};
use fl_events::ToolResult;
use fl_proto_services::chats::{ChatComputer, ChatsArgs, LedAccess, LedPermissions, LedSandbox};
use fl_proto_services::led::{Direction, LedComputer, LedEntry, LedProject, LedRequest};
use serde_json::json;

use super::away::LedResult;
use super::away_computers::{find_computer, folder_of, folder_there, list_computers, made_folder};
use super::code::PackOrder;
use super::daemon::{LONG, field, new_package_id};
use super::deps::{ChatDeps, fail};
use super::service::{Core, about};
use super::start::{Leader, repository_state};

const MAX_KNOWN: usize = 200;

/// Access of the leading chat: a chat it leads elsewhere gets no more than this.
fn access_of(deps: &ChatDeps) -> LedAccess {
    let config = (deps.config)();
    let own = &config.permissions;
    LedAccess {
        permissions: LedPermissions {
            read: own.read,
            write: own.write,
            shell: own.shell,
            network: own.network,
            mcp: own.mcp,
            skill: own.skill,
            external_path: own.external_path,
            destructive: own.destructive,
        },
        sandbox: LedSandbox {
            enabled: config.sandbox.enabled,
            allow_network: config.sandbox.allow_network,
        },
    }
}

/// Why the computer cannot take the chat, if it cannot.
fn refusal(computer: &LedComputer, address: &str) -> Option<String> {
    let name = &computer.name;
    if !computer.online {
        return Some(format!("{name} is offline. Nothing was started."));
    }
    if !computer.able {
        return Some(format!("Flecten on {name} is too old to lead chats there."));
    }
    let models = computer.models.as_ref()?;
    if models.iter().any(|known| known == address) {
        return None;
    }
    let model = address.split_once('/').map_or(address, |(_, model)| model);
    let ending = format!("/{model}");
    let same: Vec<&str> = models
        .iter()
        .map(String::as_str)
        .filter(|known| known.ends_with(&ending))
        .collect();
    let fitting = if same.is_empty() {
        models.iter().map(String::as_str).collect()
    } else {
        same
    };
    let fitting = fitting[..fitting.len().min(30)].join(", ");
    let fitting = if fitting.is_empty() {
        "nothing"
    } else {
        &fitting
    };
    Some(format!(
        "{address} is not connected on {name}. Connected there: {fitting}."
    ))
}

/// A start under way.
struct Journey<'a> {
    deps: &'a ChatDeps,
    signal: &'a Abort,
    entry: LedEntry,
    package: String,
    /// The code of the folder goes along.
    carried: bool,
}

impl Journey<'_> {
    async fn record(&self) -> Result<()> {
        let request = LedRequest::Record {
            entry: Box::new(self.entry.clone()),
        };
        self.deps.ask(&request, &Abort::new()).await.map(drop)
    }

    /// Brings the code of the leader's folder there.
    async fn carry(&mut self) -> Result<()> {
        let (deps, signal) = (self.deps, self.signal);
        let folder = folder_of(deps, &self.entry.leader);
        let commits = deps.code.commits(folder.clone(), signal.clone()).await?;
        let query = json!({ "type": "chat.move.known", "commits": commits });
        let reply = self.relay(query).await?;
        let known: Vec<String> = field(reply, "known")?;
        if known.len() > MAX_KNOWN {
            return Err(Error::invalid("The computer named too many commits."));
        }
        let order = PackOrder {
            folder: folder.clone(),
            dir: deps.code.package(&self.package)?,
            id: self.package.clone(),
            known,
            base: None,
        };
        let code = deps.code.pack(order, signal.clone()).await?;
        self.entry.base = Some(code.work.clone());
        self.record().await?;
        let chat = self.entry.chat.clone();
        deps.code
            .keep(folder, chat, code.work.clone(), signal.clone())
            .await?;
        let request = LedRequest::Transfer {
            computer: self.entry.computer.clone(),
            id: self.package.clone(),
            direction: Direction::Send,
            file: code.file.clone(),
        };
        deps.ask_for(&request, signal, LONG).await?;
        let LedEntry { chat, title, .. } = &self.entry;
        let land = json!({ "type": "code.land", "code": code, "chat": chat, "title": title });
        self.relay(land).await.map(drop)
    }

    async fn relay(&self, command: serde_json::Value) -> Result<serde_json::Value> {
        self.deps
            .relay(&self.entry.computer, &self.entry.cwd, command, self.signal)
            .await
    }

    async fn go(&mut self, leader: &Leader, args: &ChatsArgs) -> Result<LedResult> {
        // Known to the daemon before anything goes there: one drop then takes all of it back.
        self.record().await?;
        self.signal.check()?;
        if self.carried {
            self.carry().await?;
        }
        let name = host_name();
        let name = Some(utf16::head(&name, 80)).filter(|name| !name.is_empty());
        let mut start = json!({
            "operation": "start",
            "title": self.entry.title,
            "brief": args.brief,
            "model": self.entry.model,
        });
        if let Some(reasoning) = args.reasoning {
            start["reasoning"] = json!(reasoning);
        }
        let command = json!({
            "type": "chats.led",
            "leader": {
                "id": leader.id,
                "title": utf16::head(&leader.title, 200),
                "computer": name.unwrap_or("Computer"),
            },
            "args": start,
            "access": access_of(self.deps),
            "chat": self.entry.chat,
        });
        let result: LedResult = field(self.relay(command).await?, "result")?;
        if !result.ok {
            return Err(Error::internal(result.output));
        }
        self.signal.check()?;
        Ok(result)
    }
}

impl Core {
    pub(super) async fn start_away(
        &self,
        leader: &Leader,
        args: &ChatsArgs,
        wanted: &str,
        signal: &Abort,
    ) -> Result<ToolResult> {
        let deps = &*self.deps;
        let listed = list_computers(deps, signal).await?;
        let (computer, repository) = (
            find_computer(&listed.computers, wanted)?,
            listed.repository.as_ref(),
        );
        let model = args.model.clone().unwrap_or_default();
        if let Some(refusal) = refusal(computer, &model) {
            return Ok(fail(refusal));
        }
        let (at, name) = (&computer.id, &computer.name);
        // Only a project has `git_changed`: a chat without one never carries a folder.
        let folder = folder_of(deps, &leader.id);
        let git = deps.git_changed.is_some() && repository_state(&folder).await?.0;
        let mut target = folder_there(computer, repository);
        if let Some(folder) = &args.folder {
            target = computer
                .projects
                .iter()
                .find(|project| project.path == *folder)
                .cloned();
            if target.is_none() {
                let folders: Vec<&str> = computer
                    .projects
                    .iter()
                    .map(|project| project.path.as_str())
                    .collect();
                let folders = if folders.is_empty() {
                    "none".to_owned()
                } else {
                    folders.join(", ")
                };
                return Ok(fail(format!(
                    "{folder} is not a folder of {name}. Its folders: {folders}."
                )));
            }
        } else if target.is_none() && !git {
            return Ok(fail(
                "This folder is not a Git repository, so its code cannot travel. Run git init and commit here, or give folder: a folder of that computer to work in.",
            ));
        }
        let same = |project: &LedProject| {
            repository.is_some() && project.repository.as_ref() == repository
        };
        let own = args.folder.is_none()
            || args.folder == computer.made
            || target.as_ref().is_some_and(same);
        signal.check()?;
        let package = new_package_id();
        let leader_cwd = deps.cwd.to_string_lossy().into_owned();
        let mut made = None;
        let target = match target {
            Some(target) => target,
            None => {
                let request = LedRequest::Folder {
                    computer: at.clone(),
                    id: package.clone(),
                    leader_cwd: leader_cwd.clone(),
                };
                // Not the signal of the run: a folder made there must be known here to be removed
                // again.
                // shortcut: a connection lost between making and answering leaves an empty folder
                // there; let the other side drop folders nobody recorded if that ever matters.
                let cwd: String = field(deps.ask(&request, &Abort::new()).await?, "cwd")?;
                made = Some(package.clone());
                made_folder(cwd)
            }
        };
        if !target.trusted {
            return Ok(fail(format!(
                "{} is not trusted on {name}. Trust it there: open this folder of {name} in Flecten and accept the trust prompt, then start again.",
                target.path
            )));
        }
        let title = args.title.clone().unwrap_or_default();
        let entry = LedEntry {
            computer: at.clone(),
            computer_name: name.clone(),
            cwd: target.path,
            chat: new_id("s"),
            title,
            model,
            leader: leader.id.clone(),
            leader_cwd,
            projectless: deps.git_changed.is_none(),
            base: None,
            state: "working".to_owned(),
            end: None,
            made,
            seen: None,
        };
        let mut journey = Journey {
            deps,
            signal,
            entry,
            package,
            carried: git && own,
        };
        let started = journey.go(leader, args).await;
        let Journey {
            entry,
            package,
            carried,
            ..
        } = journey;
        if started.is_err() {
            // Nothing of a start that did not finish stays there; a computer that is away hears it
            // later.
            let request = LedRequest::End {
                chats: vec![entry.chat.clone()],
                drop: true,
            };
            let _ = deps.ask(&request, &Abort::new()).await;
        }
        if carried && let Ok(dir) = deps.code.package(&package) {
            deps.clean(at, &package, dir).await;
        }
        let travelled = if carried {
            "The code is there as it is here, uncommitted work included, ignored files left out."
        } else {
            "None of your files went there: it works on what that folder holds."
        };
        let output = format!(
            "{} It runs on {name} in {}. {travelled} Flecten wakes you when it finishes or asks.",
            started?.output, entry.cwd
        );
        let place = (
            ChatComputer {
                id: at.clone(),
                name: name.clone(),
            },
            entry.cwd,
        );
        Ok(about(
            output,
            &entry.chat,
            &entry.title,
            Some(&entry.model),
            Some(place),
        ))
    }
}
