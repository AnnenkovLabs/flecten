//! The leader's side of the chats on other computers.

use fl_base::markdown::markdown_value;
use fl_base::{Abort, Result};
use fl_events::ToolResult;
use fl_exec::sandbox::SandboxApply;
use fl_proto_services::chats::{ChatComputer, ChatOperation, ChatsArgs, Code};
use fl_proto_services::led::{Direction, LedRequest};
use serde::Deserialize;
use serde_json::{Value, json};

use super::away_computers::{
    computers_result, find_computer, folder_of, folder_there, list_computers, models_there,
};
use super::code::ApplyOrder;
use super::daemon::{AwayEntry, LONG, field, new_package_id};
use super::deps::fail;
use super::service::{Core, about};
use super::start::Leader;

/// The only part of a result that travels.
#[derive(Deserialize)]
pub(super) struct LedResult {
    pub(super) ok: bool,
    pub(super) output: String,
}

fn offline(entry: &AwayEntry, then: &str) -> ToolResult {
    let entry = &entry.entry;
    fail(format!(
        "{} is offline. Last known state of chat {}: {}. {then}",
        entry.computer_name, entry.chat, entry.state
    ))
}

fn done(output: String, entry: &AwayEntry) -> ToolResult {
    let entry = &entry.entry;
    let (id, name) = (entry.computer.clone(), entry.computer_name.clone());
    let model = Some(entry.model.as_str()).filter(|model| !model.is_empty());
    let place = (ChatComputer { id, name }, entry.cwd.clone());
    about(output, &entry.chat, &entry.title, model, Some(place))
}

impl Core {
    /// Runs what belongs to another computer; nothing for what belongs to this one.
    pub(super) async fn elsewhere(
        &self,
        leader: &str,
        args: &ChatsArgs,
        signal: &Abort,
    ) -> Result<Option<ToolResult>> {
        if args.operation == ChatOperation::Computers {
            return computers_result(&self.deps, signal).await.map(Some);
        }
        let starts = args.operation == ChatOperation::Start;
        if let Some(computer) = &args.computer {
            if !starts {
                return self
                    .on_computer(leader, args, computer, signal)
                    .await
                    .map(Some);
            }
            let leader = Leader {
                id: leader.to_owned(),
                title: self.title_of(leader).await?,
            };
            return self
                .start_away(&leader, args, computer, signal)
                .await
                .map(Some);
        }
        if starts && args.folder.is_some() {
            return Ok(Some(fail("folder needs computer.")));
        }
        let Some(id) = args.id.as_deref() else {
            return Ok(None);
        };
        if self.is_local(id).await? {
            return Ok(None);
        }
        match self.away_entry(id, signal).await? {
            Some(entry) => self.on_chat(leader, args, &entry, signal).await.map(Some),
            None => Ok(None),
        }
    }

    async fn away_entry(&self, id: &str, signal: &Abort) -> Result<Option<AwayEntry>> {
        let entries = self.deps.away_entries(signal).await?;
        Ok(entries.into_iter().find(|known| known.entry.chat == id))
    }

    /// One operation of `chats` run by the service over there.
    async fn there(
        &self,
        leader: &str,
        computer: &str,
        cwd: &str,
        args: &ChatsArgs,
        signal: &Abort,
    ) -> Result<LedResult> {
        let args = ChatsArgs {
            computer: None,
            folder: None,
            ..args.clone()
        };
        let command = json!({
            "type": "chats.led",
            "leader": { "id": leader, "title": "", "computer": "Computer" },
            "args": args,
        });
        field(
            self.deps.relay(computer, cwd, command, signal).await?,
            "result",
        )
    }

    async fn on_chat(
        &self,
        leader: &str,
        args: &ChatsArgs,
        entry: &AwayEntry,
        signal: &Abort,
    ) -> Result<ToolResult> {
        let AwayEntry {
            entry: chat,
            online,
        } = entry;
        let (id, name) = (&chat.chat, &chat.computer_name);
        let reads = args.operation == ChatOperation::Read;
        if !reads && chat.leader != leader {
            return Ok(fail(format!("This chat does not lead {id}.")));
        }
        if args.operation == ChatOperation::Apply {
            return self.apply_away(leader, entry, signal).await;
        }
        if args.operation == ChatOperation::Stop {
            let request = LedRequest::End {
                chats: vec![id.clone()],
                drop: false,
            };
            let answer = self.deps.ask(&request, signal).await?;
            let delivered: Vec<String> = field(answer, "delivered")?;
            let output = if delivered.contains(id) {
                format!("Stopped chat {id} on {name}.")
            } else {
                format!("{name} is offline: chat {id} is stopped when it returns.")
            };
            return Ok(done(output, entry));
        }
        if !online {
            let then = if reads {
                "More can be read once it is back."
            } else {
                "Nothing was sent."
            };
            return Ok(offline(entry, then));
        }
        let result = self
            .there(leader, &chat.computer, &chat.cwd, args, signal)
            .await?;
        if !result.ok {
            return Ok(fail(result.output));
        }
        let mut output = result.output;
        if reads {
            let name = markdown_value(name);
            output += &format!("\n\nThis chat runs on {name} in {}.", chat.cwd);
        }
        Ok(done(output, entry))
    }

    /// A chat or list of a named computer, one it was not started from here included.
    async fn on_computer(
        &self,
        leader: &str,
        args: &ChatsArgs,
        computer: &str,
        signal: &Abort,
    ) -> Result<ToolResult> {
        let listed = list_computers(&self.deps, signal).await?;
        let computer = find_computer(&listed.computers, computer)?;
        if args.operation == ChatOperation::Models {
            return Ok(models_there(computer, args.query.as_deref()));
        }
        if let Some(id) = &args.id
            && let Some(entry) = self.away_entry(id, signal).await?
        {
            return self.on_chat(leader, args, &entry, signal).await;
        }
        let name = &computer.name;
        if !matches!(args.operation, ChatOperation::List | ChatOperation::Read) {
            let id = args.id.as_deref().unwrap_or_default();
            return Ok(fail(format!("This chat does not lead {id} on {name}.")));
        }
        if !computer.online {
            return Ok(fail(format!("{name} is offline.")));
        }
        let Some(project) = folder_there(computer, listed.repository.as_ref()) else {
            return Ok(fail(format!("This project has no folder on {name} yet.")));
        };
        let result = self
            .there(leader, &computer.id, &project.path, args, signal)
            .await?;
        Ok(ToolResult {
            ok: result.ok,
            output: result.output,
            ..ToolResult::default()
        })
    }

    async fn apply_away(
        &self,
        leader: &str,
        entry: &AwayEntry,
        signal: &Abort,
    ) -> Result<ToolResult> {
        let AwayEntry {
            entry: chat,
            online,
        } = entry;
        if !online {
            return Ok(offline(entry, "Nothing was applied."));
        }
        let (id, name) = (&chat.chat, &chat.computer_name);
        let Some(base) = chat.base.clone().filter(|base| !base.is_empty()) else {
            return Ok(fail(format!(
                "Nothing can be brought back from chat {id}: it got no code from here, or its sandbox there is gone. What it did stays on {name}, in {} or its sandbox there.",
                chat.cwd
            )));
        };
        let folder = folder_of(&self.deps, leader);
        let package = new_package_id();
        let dir = self.deps.code.package(&package)?;
        let command = json!({ "type": "code.pack", "id": package, "chat": id, "leader": leader });
        let reply = self
            .deps
            .relay(&chat.computer, &chat.cwd, command, signal)
            .await?;
        let order = async {
            let packed: Value = field(reply, "packed")?;
            let code = Code::parse(packed)?;
            let request = LedRequest::Transfer {
                computer: chat.computer.clone(),
                id: package.clone(),
                direction: Direction::Fetch,
                file: code.file.clone(),
            };
            self.deps.ask_for(&request, signal, LONG).await?;
            let order = ApplyOrder {
                folder: folder.clone(),
                dir: dir.clone(),
                code,
                base,
            };
            self.deps.code.apply(order, signal.clone()).await
        };
        let applied = order.await;
        self.deps.clean(&chat.computer, &package, dir).await;
        Ok(match applied? {
            SandboxApply::Applied { files } => {
                self.deps.files_changed();
                let folder = folder.display();
                let output = format!(
                    "Applied {files} file(s) of the chat on {name} to {folder} as uncommitted changes."
                );
                done(output, entry)
            }
            SandboxApply::NoChanges => fail("The chat changed nothing."),
            SandboxApply::Conflict { detail } => fail(format!(
                "The changes conflict with your folder, nothing was applied. {detail}"
            )),
        })
    }

    /// The chats on other computers, for the list of this one.
    pub(super) async fn away_section(&self, signal: &Abort) -> Result<String> {
        let entries = self.deps.away_entries(signal).await?;
        if entries.is_empty() {
            return Ok(String::new());
        }
        let mut lines = vec![String::new(), "## On other computers".to_owned()];
        for AwayEntry { entry, online } in &entries {
            let away = if *online { "" } else { " (offline)" };
            lines.extend([
                format!("- id: {}", entry.chat),
                format!("  title: {}", markdown_value(&entry.title)),
                format!("  computer: {}{away}", markdown_value(&entry.computer_name)),
                format!("  state: {}", entry.state),
                format!("  model: {}", entry.model),
                format!("  leader: {}", entry.leader),
            ]);
        }
        Ok(lines.join("\n"))
    }

    /// The leading chat was stopped: its chats elsewhere stop too.
    pub(super) async fn stop_away(&self, leader: &str) -> Result<()> {
        let signal = Abort::new();
        let mut entries = self.deps.away_entries(&signal).await?;
        entries.retain(|entry| entry.entry.leader == leader);
        if entries.is_empty() {
            return Ok(());
        }
        let chats = entries.into_iter().map(|entry| entry.entry.chat).collect();
        self.deps
            .ask(&LedRequest::End { chats, drop: false }, &signal)
            .await
            .map(drop)
    }

    pub(super) async fn forget_away(&self, leader: &str) -> Result<()> {
        if !self.deps.has_daemon() {
            return Ok(());
        }
        let request = LedRequest::Forget {
            leader: leader.to_owned(),
        };
        self.deps.ask(&request, &Abort::new()).await.map(drop)
    }
}
