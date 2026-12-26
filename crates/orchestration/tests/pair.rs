//! Chat services for tests: one alone, and two with a fake daemon between them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::TempDir;
use fl_base::{Abort, BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_events::ToolResult;
use fl_exec::sandbox::{NewSandbox, SandboxApply, SandboxOwner, SandboxOwnerKind};
use fl_orchestration::{
    ApplyOrder, CapEngine, ChatDeps, ChatService, CodeTravel, LandOrder, Landed, LedCaps,
    PackOrder, chat_commands,
};
use fl_ports::{CommandInput, CommandTable, DaemonLink, LedChats, PermissionEngine};
use fl_proto_services::chats::{ChatsArgs, Code};
use serde_json::{Value, json};

use crate::support::{Fake, config, folder, lock, repository, signal};

pub fn args(value: Value) -> ChatsArgs {
    serde_json::from_value(value).unwrap()
}

pub fn start(extra: Value) -> ChatsArgs {
    let mut start = json!({
        "operation": "start", "title": "Second opinion", "brief": "Write made.txt.",
        "model": "test/led",
    });
    let fields = start.as_object_mut().unwrap();
    fields.extend(extra.as_object().unwrap().clone());
    args(start)
}

pub fn links(cwd: &Path) -> Value {
    let text = std::fs::read_to_string(cwd.join(".flecten/chats.json")).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["links"].take()
}

pub fn no_engine() -> CapEngine {
    Arc::new(|_, _| -> Arc<dyn PermissionEngine> { unreachable!() })
}

/// What led chats of a folder work with, without other computers.
pub async fn deps(cwd: &Path, fake: &Fake, config: Arc<HarnessConfig>) -> ChatDeps {
    ChatDeps {
        cwd: cwd.to_owned(),
        config: Arc::new(move || Arc::clone(&config)),
        pool: Arc::new(fake.clone()),
        logs: Arc::new(fake.clone()),
        models: Arc::new(fake.clone()),
        names: Arc::new(fake.clone()),
        trusted: Arc::new(|| true),
        git_changed: Some(Arc::new(|_| {})),
        caps: LedCaps::load(cwd, no_engine()).await.unwrap(),
        code: Arc::new(Travel {
            profile: cwd.join(".flecten"),
            done: Arc::default(),
        }),
        daemon: None,
    }
}

/// Code that travels: it is written down, and landing makes a real sandbox.
pub struct Travel {
    profile: PathBuf,
    done: Arc<Mutex<Vec<String>>>,
}

impl Travel {
    fn note(&self, what: String) {
        lock(&self.done).push(what);
    }
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

impl CodeTravel for Travel {
    fn package(&self, id: &str) -> Result<PathBuf> {
        Ok(self.profile.join(id))
    }

    fn repository(&self, _: PathBuf) -> BoxFuture<'static, Option<String>> {
        Box::pin(async { Some("example.com/team/project".to_owned()) })
    }

    fn commits(&self, _: PathBuf, _: Abort) -> BoxFuture<'static, Result<Vec<String>>> {
        Box::pin(async { Ok(vec!["c1".to_owned()]) })
    }

    fn pack(&self, order: PackOrder, _: Abort) -> BoxFuture<'static, Result<Code>> {
        let base = if order.base.is_some() {
            "on its base"
        } else {
            "whole"
        };
        self.note(format!(
            "pack {} {base}, known {}",
            name(&order.folder),
            order.known.len()
        ));
        let work = if order.base.is_some() { "b" } else { "a" }.repeat(40);
        let code = json!({
            "id": order.id, "work": work,
            "file": { "name": "code.bundle", "bytes": 1, "sha256": "0".repeat(64) },
        });
        Box::pin(async move { Ok(Code::parse(code)?) })
    }

    fn keep(&self, _: PathBuf, _: String, _: String, _: Abort) -> BoxFuture<'static, Result<()>> {
        self.note("keep".to_owned());
        Box::pin(async { Ok(()) })
    }

    fn apply(&self, order: ApplyOrder, _: Abort) -> BoxFuture<'static, Result<SandboxApply>> {
        self.note(format!(
            "apply to {} against {}",
            name(&order.folder),
            &order.base[..1]
        ));
        Box::pin(async { Ok(SandboxApply::Applied { files: 1 }) })
    }

    fn land(&self, order: LandOrder, _: Abort) -> BoxFuture<'static, Result<Landed>> {
        self.note("land".to_owned());
        Box::pin(async move {
            let (kind, session_id) = (SandboxOwnerKind::Chat, Some(order.chat));
            let owner = SandboxOwner {
                kind,
                label: order.title,
                session_id,
            };
            let record = order.sandboxes.create(NewSandbox::new(owner)).await?.record;
            Ok(Landed {
                folder: record.path,
                branch: record.branch,
            })
        })
    }

    fn unland(&self, _: PathBuf, _: String, _: Abort) -> BoxFuture<'static, Result<()>> {
        self.note("unland".to_owned());
        Box::pin(async { Ok(()) })
    }
}

/// The daemon of this computer, which reaches the other one while it is online.
pub struct Link {
    pub there: CommandTable,
    pub computer: Mutex<Value>,
    pub entries: Mutex<Vec<Value>>,
    pub asked: Mutex<Vec<Value>>,
    /// A step on which the run that waits is stopped.
    pub abort: Mutex<Option<(String, Abort)>>,
}

impl Link {
    fn online(&self) -> bool {
        lock(&self.computer)["online"] == true
    }

    fn answer(self: Arc<Self>, body: Value) -> BoxFuture<'static, Result<Value>> {
        lock(&self.asked).push(body.clone());
        let step = body["command"]["type"]
            .as_str()
            .or(body["op"].as_str())
            .unwrap();
        lock(&self.abort).take_if(|(at, run)| {
            *at == step && {
                run.cancel();
                true
            }
        });
        Box::pin(async move {
            Ok(match body["op"].as_str().unwrap() {
                "computers" => json!({
                    "self": { "name": "Here", "freeCores": 4, "running": 1 },
                    "computers": [lock(&self.computer).clone()],
                }),
                "folder" => json!({ "cwd": lock(&self.computer)["projects"][0]["path"] }),
                "record" => {
                    let entry = body["entry"].clone();
                    let mut entries = lock(&self.entries);
                    entries.retain(|known| known["chat"] != entry["chat"]);
                    entries.push(entry);
                    json!({})
                }
                "entries" => {
                    let mut entries = lock(&self.entries).clone();
                    entries
                        .iter_mut()
                        .for_each(|entry| entry["online"] = self.online().into());
                    json!({ "entries": entries })
                }
                "command" if body["command"]["type"] == "chat.move.known" => {
                    json!({ "reply": { "known": ["c1"] } })
                }
                "command" => {
                    let reply = self
                        .there
                        .call(CommandInput::parse(body["command"].clone())?);
                    json!({ "reply": reply.await? })
                }
                "end" if body["drop"] == true => {
                    self.drop_there(&body["chats"][0]).await?;
                    json!({ "delivered": body["chats"] })
                }
                "end" if self.online() => json!({ "delivered": body["chats"] }),
                "end" => json!({ "delivered": [] }),
                _ => json!({}),
            })
        })
    }

    async fn drop_there(&self, chat: &Value) -> Result<()> {
        lock(&self.entries).retain(|entry| entry["chat"] != *chat);
        let command = json!({
            "type": "chats.led", "drop": true,
            "leader": { "id": "lead", "title": "", "computer": "Here" },
            "args": { "operation": "stop", "id": chat },
        });
        self.there
            .call(CommandInput::parse(command)?)
            .await
            .map(drop)
    }
}

struct Daemon(Arc<Link>);

impl DaemonLink for Daemon {
    fn known(&self) -> bool {
        true
    }

    fn call(
        &self,
        _: &'static str,
        path: String,
        body: Option<Value>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<Value>> {
        assert_eq!(path, "/v1/computers/led");
        let answer = Arc::clone(&self.0).answer(body.unwrap());
        Box::pin(async move {
            let answer = answer.await;
            signal.check()?;
            answer
        })
    }

    fn command_timeout(&self, _: &str, otherwise: Duration) -> Duration {
        otherwise
    }
}

pub struct Pair {
    pub root: TempDir,
    pub here: Fake,
    pub there: Fake,
    pub link: Arc<Link>,
    pub lead: ChatService,
    pub led: ChatService,
    pub done: Arc<Mutex<Vec<String>>>,
}

async fn side(root: &Path, who: &str, done: &Arc<Mutex<Vec<String>>>) -> (Fake, ChatDeps) {
    let project = root.join(who);
    repository(&project, &[("note.txt", "committed\n")]);
    let config = config(&root.join(format!("{who}-sandboxes")));
    let fake = Fake::new(&project, Arc::clone(&config));
    let travel = Travel {
        profile: root.join(format!("{who}-moves")),
        done: Arc::clone(done),
    };
    let deps = ChatDeps {
        code: Arc::new(travel),
        ..deps(&project, &fake, config).await
    };
    (fake, deps)
}

pub async fn pair() -> Pair {
    let (root, done) = (folder(), Arc::default());
    let (there, deps) = side(&root, "there", &done).await;
    let led = ChatService::new(deps);
    let (here, deps) = side(&root, "here", &done).await;
    here.chat("lead", "Delegate it.");
    let link = Arc::new(Link {
        there: chat_commands(Some(led.clone())),
        computer: Mutex::new(json!({
            "id": "c_there", "name": "Desk", "online": true, "able": true, "freeCores": 7.5,
            "running": 0, "models": ["test/led"], "made": null,
            "projects": [{
                "path": root.join("there"), "repository": "example.com/team/project",
                "trusted": true,
            }],
        })),
        entries: Mutex::default(),
        asked: Mutex::default(),
        abort: Mutex::default(),
    });
    let daemon: Arc<dyn DaemonLink> = Arc::new(Daemon(Arc::clone(&link)));
    let lead = ChatService::new(ChatDeps {
        daemon: Some(daemon),
        ..deps
    });
    Pair {
        root,
        here,
        there,
        link,
        lead,
        led,
        done,
    }
}

impl Pair {
    pub async fn run(&self, value: Value) -> ToolResult {
        self.lead.execute("lead", args(value), signal()).await
    }

    pub async fn start(&self) -> (String, ToolResult) {
        let result = self
            .lead
            .execute("lead", start(json!({ "computer": "desk" })), signal());
        let result = result.await;
        assert!(result.ok, "{:?}", result.error);
        let data = result.data.clone().unwrap();
        assert_eq!(data["computer"], json!({ "id": "c_there", "name": "Desk" }));
        (data["sessionId"].as_str().unwrap().to_owned(), result)
    }

    pub fn made(&self) -> usize {
        std::fs::read_dir(self.root.join("there-sandboxes")).map_or(0, Iterator::count)
    }
}
