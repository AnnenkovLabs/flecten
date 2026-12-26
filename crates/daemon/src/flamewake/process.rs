//! The engine as a child: where it is, how it starts and what its pipes carry.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use fl_base::lines::pump_lines;
use fl_base::redact::redact;
use fl_base::{Error, Result, task};
use fl_config::load_secrets;
use fl_daemon_core::MAX_RUNTIME_LINE_CHARS;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{mpsc, watch};

use super::engine::{Child, Flamewake, FlamewakeOptions, KEY};

const DRAIN: Duration = Duration::from_secs(2);

pub(super) fn binary(options: &FlamewakeOptions) -> Option<PathBuf> {
    if options.server {
        return None;
    }
    let name = match cfg!(windows) {
        true => "flecten-flamewake.exe",
        false => "flecten-flamewake",
    };
    let named = options.env.get(std::ffi::OsStr::new("FLECTEN_FLAMEWAKE"));
    let path = match named.filter(|path| !path.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe().ok()?.parent()?.join(name),
    };
    path.exists().then_some(path)
}

impl Flamewake {
    pub(super) async fn launch(&self, path: PathBuf) -> Result<()> {
        let memory = self.options.profile.join("atlas").join("flamewake");
        fl_base::fs::create_dir_durable(&memory, Some(0o700))?;
        let saved = load_secrets(&self.options.profile, vec![KEY.to_owned()]).await;
        let key = saved
            .get(KEY)
            .filter(|key| !key.is_empty())
            .cloned()
            .or_else(|| {
                let value = self.options.env.get(std::ffi::OsStr::new(KEY))?;
                Some(value.to_string_lossy().into_owned())
            });
        let mut command = Command::new(path);
        command
            .env_clear()
            .envs(&self.options.env)
            .env("FLAMEWAKE_MEMORY", &memory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            self.register(&key);
            command.env(KEY, key);
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn()?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(Error::internal("the engine has no pipes"));
        };
        let (input, mut lines) = mpsc::unbounded_channel::<String>();
        let kill = Arc::new(tokio::sync::Notify::new());
        let (over, finished) = watch::channel(false);
        self.lock().child = Some(Child {
            input,
            kill: Arc::clone(&kill),
            finished,
        });
        task::spawn(
            "flamewake input",
            Box::pin(async move {
                while let Some(line) = lines.recv().await {
                    if stdin.write_all(line.as_bytes()).await.is_err() {
                        return;
                    }
                }
            }),
        );
        let output = {
            let (engine, invalid) = (self.this.clone(), self.this.clone());
            pump_lines(
                Box::new(stdout),
                MAX_RUNTIME_LINE_CHARS,
                Box::new(move |text: &str| {
                    if let Some(engine) = engine.upgrade() {
                        engine.receive(text);
                    }
                }),
                Box::new(move || {
                    if let Some(engine) = invalid.upgrade() {
                        engine.log("Invalid engine output.");
                    }
                }),
            )
        };
        let errors = {
            let (engine, invalid) = (self.this.clone(), self.this.clone());
            pump_lines(
                Box::new(stderr),
                MAX_RUNTIME_LINE_CHARS,
                Box::new(move |text: &str| {
                    if let Some(engine) = engine.upgrade() {
                        engine.log(&redact(&engine.mask(text)));
                    }
                }),
                Box::new(move || {
                    if let Some(engine) = invalid.upgrade() {
                        engine.log("Invalid engine output.");
                    }
                }),
            )
        };
        let engine = self.this.clone();
        task::spawn(
            "flamewake",
            Box::pin(async move {
                let mut drained = Box::pin(async { tokio::join!(output, errors) });
                let mut done = false;
                let status = loop {
                    tokio::select! {
                        status = child.wait() => break status,
                        _ = &mut drained, if !done => done = true,
                        () = kill.notified() => { let _ = child.start_kill(); }
                    }
                };
                if !done {
                    let _ = tokio::time::timeout(DRAIN, drained).await;
                }
                if let Some(engine) = engine.upgrade() {
                    engine.exited(status.ok().and_then(|status| status.code()));
                }
                over.send_replace(true);
            }),
        );
        Ok(())
    }
}
