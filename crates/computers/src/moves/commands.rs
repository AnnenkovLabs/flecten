//! The commands, and the checks before a move starts.

use super::*;

/// One side of a move, checked to be able to take part.
pub(super) struct Side {
    location: Option<String>,
    name: String,
    /// Empty for a target whose folder is still to be made.
    cwd: Option<String>,
    projectless: bool,
}

/// The added computer a command names, nothing for this one.
pub(super) fn location(end: Option<&Value>) -> Result<Option<String>> {
    match end.and_then(|end| end.get("location")) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(local)) if local == "local" => Ok(None),
        id => Ok(Some(computer(id)?.to_owned())),
    }
}

pub(super) fn session(command: &CommandInput) -> Result<&str> {
    required(command.get("sessionId"), 1, 200)
}

impl Moves {
    pub(crate) async fn command(self: &Arc<Self>, command: &CommandInput) -> Result<JsonObject> {
        let value = match command.kind() {
            "computers.move.look" => {
                let session = session(command)?;
                let source = command.get("from");
                required(source.and_then(|from| from.get("cwd")), 1, 4096)?;
                let from = self.side(source, "from")?;
                json!({ "look": self.look(&from, session).await? })
            }
            "computers.move" => json!({ "move": self.begin(command).await? }),
            "computers.move.cancel" => {
                let id = command
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?;
                self.loaded().await;
                let run = lock(&self.state)
                    .runs
                    .iter()
                    .find(|run| run.journal().mv.id == id)
                    .cloned()
                    .ok_or_else(|| move_error(MoveErrorCode::Failed, "This move is not known."))?;
                run.take_back().await?;
                self.changed();
                let mv = run.journal().mv.clone();
                json!({ "move": mv })
            }
            _ => {
                self.loaded().await;
                json!({ "moves": self.list() })
            }
        };
        match value {
            Value::Object(fields) => Ok(fields),
            _ => Err(invalid()),
        }
    }

    /// A side of a move as named by a command, refused when it cannot take part now.
    pub(super) fn side(&self, input: Option<&Value>, end: &str) -> Result<Side> {
        let input = input
            .filter(|input| input.is_object())
            .ok_or_else(invalid)?;
        let cwd = optional(input.get("cwd"), 1, 4096)?;
        let Some(location) = location(Some(input))? else {
            let cwd = cwd.map(|cwd| canonical_path(Path::new(cwd))).transpose()?;
            let scratch = canonical_path(&self.hub.options.profile.join("projectless"))?;
            let projectless = cwd.as_ref() == Some(&scratch);
            return Ok(Side {
                location: None,
                name: computer_name(),
                cwd: cwd.map(|cwd| cwd.to_string_lossy().into_owned()),
                projectless,
            });
        };
        let connection = self.hub.connection(&location).ok_or_else(|| {
            move_error(MoveErrorCode::Offline, "This computer is not in the list.")
        })?;
        let old = || {
            let text = format!("Flecten on the {end} computer is too old.");
            move_error(MoveErrorCode::Outdated, &text)
        };
        match connection.status() {
            ComputerStatus::Online => {}
            ComputerStatus::Outdated => return Err(old()),
            _ => {
                return Err(move_error(
                    MoveErrorCode::Offline,
                    "The computer is offline.",
                ));
            }
        }
        if !connection.computer().features.iter().any(|f| f == "move") {
            return Err(old());
        }
        let cwd = cwd.map(str::to_owned);
        let projectless = connection
            .projects()
            .iter()
            .any(|project| Some(&project.path) == cwd.as_ref() && project.project_root.is_none());
        Ok(Side {
            location: Some(location),
            name: connection.name(),
            cwd,
            projectless,
        })
    }

    pub(super) async fn look(&self, from: &Side, session: &str) -> Result<MoveLook> {
        let Some(cwd) = from.cwd.clone() else {
            return Err(move_error(MoveErrorCode::Failed, "The chat has no folder."));
        };
        let folder = Folder {
            cwd,
            projectless: from.projectless,
        };
        let command = json!({ "type": "chat.move.look", "sessionId": session });
        let location = from.location.as_deref();
        let stop = &self.host.stop;
        let mut reply = ask(self.hub.as_ref(), location, &folder, command, ASK, stop).await?;
        Ok(MoveLook::parse(reply["look"].take())?)
    }

    pub(super) async fn begin(&self, command: &CommandInput) -> Result<Move> {
        let session = session(command)?;
        let (source, target) = (command.get("from"), command.get("to"));
        let written = required(source.and_then(|from| from.get("cwd")), 1, 4096)?;
        let include = match command.get("include") {
            None => Vec::new(),
            Some(Value::Array(list)) if list.len() <= 200 => list
                .iter()
                .map(|item| required(Some(item), 1, 4096).map(str::to_owned))
                .collect::<Result<_>>()?,
            Some(_) => return Err(invalid()),
        };
        self.loaded().await;
        if location(source)? == location(target)? {
            let text = "The chat is already on that computer.";
            return Err(move_error(MoveErrorCode::Failed, text));
        }
        let from = self.side(source, "source")?;
        let to = self.side(target, "target")?;
        let _starting = {
            let mut state = lock(&self.state);
            let running = state
                .runs
                .iter()
                .any(|run| run.active() && run.journal().mv.session_id == session);
            if running || state.starting.iter().any(|chat| chat == session) {
                let text = "This chat is already moving.";
                return Err(move_error(MoveErrorCode::Busy, text));
            }
            state.starting.push(session.to_owned());
            Starting(self, session)
        };
        let look = self.look(&from, session).await?;
        if let Some(problem) = look.problems.first() {
            return Err(move_error(*problem, "The chat cannot move now."));
        }
        let new_folder = to.cwd.is_none();
        let journal = Journal {
            mv: Move {
                id: format!("mv_{}", hex(&random_bytes::<8>())),
                session_id: session.to_owned(),
                title: look.title,
                from: MoveEnd {
                    location: from.location,
                    name: from.name,
                    cwd: from.cwd.or_else(|| Some(written.to_owned())),
                },
                to: MoveEnd {
                    location: to.location,
                    name: to.name,
                    cwd: to.cwd,
                },
                state: MoveState::Moving,
                phase: MovePhase::Packing,
                bytes: 0,
                total: 0,
                error: None,
                detail: None,
                started_at: now_iso(),
                landed: None,
            },
            include,
            projectless: Scratch {
                from: from.projectless,
                to: to.projectless,
            },
            new_folder,
            manifest: None,
            taking: false,
            owes: false,
            finished_at: None,
        };
        self.host.store.save(&journal).await?;
        let mv = journal.mv.clone();
        self.run(journal);
        (self.host.changed)();
        Ok(mv)
    }
}
