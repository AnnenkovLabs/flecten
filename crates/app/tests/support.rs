use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use fl_app::{SidecarArgs, run_sidecar};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::provider::Provider;

const LIMIT: Duration = Duration::from_secs(60);
pub const CHAT: &str = "s_00000000-0000-4000-8000-000000000001";

/// A folder of this computer that is removed in the end. It is outside of the repository: its
/// instructions, skills and history would belong to the project of the test.
pub struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("fl-{:x}-{number:x}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(fl_base::paths::canonical_existing_path(&path).unwrap())
    }
}

impl Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A project and a home of its own, away from those of the person who runs the tests.
pub struct Home {
    pub dir: Folder,
    pub project: PathBuf,
}

impl Home {
    pub fn new(provider: &Provider) -> Self {
        Self::with(provider, |_| {})
    }

    /// A home whose settings differ from the usual ones.
    pub fn with(provider: &Provider, change: impl FnOnce(&mut Value)) -> Self {
        let dir = Folder::new();
        let project = dir.join("p");
        std::fs::create_dir_all(&project).unwrap();
        let mut config = json!({
            "useDefaults": false, "provider": "test", "model": "m",
            "providers": { "test": {
                "name": "Test", "protocol": "openai-chat", "baseUrl": provider.url,
                "models": { "m": {
                    "name": "M", "context": 131_072, "output": 4096, "tools": true, "reasoning": false
                } }
            } },
            "permissions": {
                "read": "allow", "write": "allow", "shell": "allow", "network": "allow",
                "mcp": "allow", "skill": "allow", "externalPath": "deny", "rules": []
            },
            "sandbox": { "enabled": false },
            "conversation": { "enabled": false },
            "skills": { "scout": { "enabled": false } },
            "catalog": { "autoRefresh": false, "ttlMs": 43_200_000 }
        });
        change(&mut config);
        std::fs::write(dir.join("config.json"), config.to_string()).unwrap();
        Self { dir, project }
    }

    /// The storage of a project that was opened before, so that a test can write into it.
    pub async fn opened(&self) {
        let roots = [self.project.clone()];
        assert!(
            !fl_store::storage_migration::inspect_storage_migration(&roots)
                .await
                .unwrap()
        );
    }

    /// Starts a sidecar in the project.
    pub fn start(&self) -> Sidecar {
        self.start_with(&[])
    }

    /// A sidecar with more variables in its environment.
    pub fn start_with(&self, env: &[(&str, &Path)]) -> Sidecar {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "support::process", "--ignored", "--nocapture"])
            .current_dir(&self.project)
            .env_clear()
            .envs(fl_base::testing::windows_variables())
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &*self.dir)
            .env("USERPROFILE", &*self.dir)
            .env("SHELL", "/bin/sh")
            .env("DO_NOT_TRACK", "1")
            .env("FLECTEN_CWD", &self.project)
            .env("FLECTEN_CONFIG", self.dir.join("config.json"))
            .env("FLECTEN_HEADLESS", "1")
            .env("FLECTEN_SECRET_BACKEND", "file")
            .env("FLECTEN_TWIN_HOME", self.dir.join("twin"))
            .env("FLECTEN_NO_REPO_MAP", "1")
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().unwrap();
        Sidecar {
            input: child.stdin.take(),
            lines: BufReader::new(child.stdout.take().unwrap()).lines(),
            log: Vec::new(),
            ended: Vec::new(),
            child,
        }
    }
}

/// The process under test, not a test.
#[test]
#[ignore = "started by the other tests with its own home"]
fn process() {
    if std::env::var_os("FLECTEN_TWIN_HOME").is_none() {
        return;
    }
    let code = run_sidecar(&SidecarArgs::from_env().unwrap());
    if format!("{code:?}") != format!("{:?}", ExitCode::SUCCESS) {
        std::process::exit(1);
    }
}

pub struct Sidecar {
    pub child: Child,
    input: Option<ChildStdin>,
    lines: Lines<BufReader<ChildStdout>>,
    /// What went over the pipes, for a test that waits in vain.
    log: Vec<String>,
    /// Runs that ended since the last command, also before that command was answered.
    ended: Vec<Value>,
}

impl Sidecar {
    pub async fn write(&mut self, line: &str) {
        self.log.push(format!("> {line}"));
        self.ended.clear();
        let input = self.input.as_mut().expect("the input is open");
        input
            .write_all(format!("{line}\n").as_bytes())
            .await
            .unwrap();
    }

    pub async fn send(&mut self, command: Value) {
        self.write(&command.to_string()).await;
    }

    /// The next message, or nothing once the process closed its output.
    pub async fn next(&mut self) -> Option<Value> {
        loop {
            let line = tokio::time::timeout(LIMIT, self.lines.next_line());
            let Ok(line) = line.await else {
                let last = &self.log[self.log.len().saturating_sub(30)..];
                panic!("no message in time after:\n{}", last.join("\n"));
            };
            let line = line.unwrap()?;
            self.log.push(line.chars().take(300).collect());
            // The test runner writes to the same output.
            let start = line.find('{').unwrap_or_default();
            if let Ok(message) = serde_json::from_str::<Value>(&line[start..]) {
                if message["type"] == "session.finished" {
                    self.ended.push(message.clone());
                }
                return Some(message);
            }
        }
    }

    pub async fn until(&mut self, is_it: impl Fn(&Value) -> bool) -> Value {
        loop {
            let message = self.next().await.expect("the process still runs");
            if is_it(&message) {
                return message;
            }
        }
    }

    pub async fn of(&mut self, kind: &str) -> Value {
        self.until(|message| message["type"] == kind).await
    }

    /// Sends a request and gives its answer.
    pub async fn ask(&mut self, mut command: Value) -> Value {
        let id = command["type"].as_str().unwrap().to_owned();
        command["requestId"] = id.as_str().into();
        self.send(command).await;
        self.until(|message| message["requestId"] == id.as_str())
            .await
    }

    /// Asks for something that has to work.
    pub async fn get(&mut self, command: Value) -> Value {
        let answer = self.ask(command).await;
        assert_eq!(answer["ok"], true, "{answer}");
        answer
    }

    /// Sends a message to a chat and gives the result of the run.
    pub async fn run(&mut self, chat: &str, prompt: &str) -> Value {
        self.run_with(chat, prompt, json!({})).await
    }

    /// A message with more than its words.
    pub async fn run_with(&mut self, chat: &str, prompt: &str, more: Value) -> Value {
        let mut command = json!({ "type": "run", "prompt": prompt, "sessionId": chat });
        for (name, value) in more.as_object().unwrap() {
            command[name] = value.clone();
        }
        self.send(command).await;
        self.finished(chat).await
    }

    pub async fn finished(&mut self, chat: &str) -> Value {
        let ended = |m: &Value| m["type"] == "session.finished" && m["sessionId"] == chat;
        if !self.ended.iter().any(ended) {
            self.until(ended).await;
        }
        let at = self.ended.iter().position(ended).unwrap();
        let message = self.ended.remove(at);
        message["result"].clone()
    }

    /// Ends the input and waits for the process.
    pub async fn end(mut self) {
        drop(self.input.take());
        while self.next().await.is_some() {}
        let ended = tokio::time::timeout(LIMIT, self.child.wait()).await;
        assert!(ended.expect("the process ends").unwrap().success());
    }
}
