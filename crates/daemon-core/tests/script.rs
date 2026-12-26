//! A runtime that lives in the test and does what the commands say.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::BoxFuture;
use fl_daemon_core::{RuntimeHandlers, RuntimeProcess, RuntimeSpawner};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::time::sleep;

pub const LOCKED: &str = "project is open in another Flecten process";

/// Speaks like a runtime. The `fake` and `delayMs` fields of a command pick the behaviour; real
/// commands never carry them.
#[derive(Default)]
pub struct Script {
    pub locked: AtomicBool,
    /// It dies before it says anything.
    pub crash: AtomicBool,
    pub busy: AtomicBool,
    /// How long it takes to stop.
    pub slow_stop: AtomicBool,
    pub starts: AtomicU32,
}

struct Fake {
    pid: u32,
    input: Mutex<Option<mpsc::UnboundedSender<String>>>,
    over: watch::Receiver<bool>,
}

impl RuntimeProcess for Fake {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn send(&self, line: &str) {
        if let Some(input) = self.input.lock().unwrap().as_ref() {
            let _ = input.send(line.to_owned());
        }
    }

    fn stop(&self) -> BoxFuture<'static, ()> {
        self.input.lock().unwrap().take();
        let mut over = self.over.clone();
        Box::pin(async move {
            let _ = over.wait_for(|over| *over).await;
        })
    }
}

impl Script {
    pub fn starts(&self) -> u32 {
        self.starts.load(SeqCst)
    }

    pub fn spawner(self: &Arc<Self>) -> RuntimeSpawner {
        let script = Arc::clone(self);
        Arc::new(move |cwd, projectless, handlers| {
            let pid = 100 + script.starts.fetch_add(1, SeqCst);
            let (input, lines) = mpsc::unbounded_channel();
            let (done, over) = watch::channel(false);
            let (script, cwd) = (Arc::clone(&script), cwd.to_owned());
            tokio::spawn(async move {
                let status =
                    json!({ "type": "status", "cwd": cwd, "projectless": projectless, "pid": pid });
                let code = script.run(&status, lines, &*handlers).await;
                if script.slow_stop.load(SeqCst) {
                    sleep(Duration::from_millis(100)).await;
                }
                handlers.exit(Some(code), None);
                done.send_replace(true);
            });
            Ok(Arc::new(Fake {
                pid,
                input: Mutex::new(Some(input)),
                over,
            }))
        })
    }

    async fn run(
        &self,
        status: &Value,
        mut lines: mpsc::UnboundedReceiver<String>,
        out: &dyn RuntimeHandlers,
    ) -> i32 {
        let write = |message: Value| out.line(&message.to_string());
        if self.locked.load(SeqCst) {
            write(json!({ "type": "error", "code": "project_locked", "message": LOCKED }));
            return 1;
        }
        if self.crash.load(SeqCst) {
            return 4;
        }
        write(status.clone());
        while let Some(line) = lines.recv().await {
            let command: Value = serde_json::from_str(&line).unwrap();
            let respond = |mut extra: Value| {
                if let Some(id) = command["requestId"].as_str() {
                    let mut answer = json!({ "type": "response", "requestId": id, "ok": true });
                    answer
                        .as_object_mut()
                        .unwrap()
                        .append(extra.as_object_mut().unwrap());
                    write(answer);
                }
            };
            if command["forRestart"] == json!(true) {
                respond(json!({ "restartable": !self.busy.load(SeqCst) }));
                continue;
            }
            match command["fake"].as_str() {
                Some("crash") => return 3,
                Some("silent") => continue,
                Some("garbage") => out.line("this is not json"),
                Some("write") => write(command["message"].clone()),
                Some("emit") => {
                    let text = command["text"].as_str().unwrap_or_default();
                    for index in 0..command["count"].as_u64().unwrap_or(1) {
                        write(
                            json!({ "type": "message.delta", "text": format!("{text}-{index}") }),
                        );
                    }
                }
                _ => {}
            }
            if let Some(delay) = command["delayMs"].as_u64() {
                sleep(Duration::from_millis(delay)).await;
            }
            if command["type"] == "hello" {
                write(status.clone());
            }
            respond(json!({ "echo": command["type"], "text": command["text"] }));
        }
        0
    }
}
