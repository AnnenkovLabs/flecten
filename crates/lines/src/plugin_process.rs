//! The process of a plugin: started, spoken to and started again.

use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use fl_base::lines::pump_lines;
use fl_base::process::end_process;
use fl_base::{Abort, Error, Result, js, json};
use fl_ports::ModuleCopy;
use fl_proto_services::lines::LinesPluginStatus;
use tokio::io::AsyncWriteExt;
use tokio::process::{ChildStdin, Command};
use tokio::sync::mpsc;

use crate::lock;
use crate::plugins::{Outgoing, Plugin};
use crate::runtime::LinesRuntime;

const LINE_MAX: usize = 4 * 1024 * 1024;
const PAUSES: [u64; 4] = [1, 2, 4, 8];
const PAUSE_MAX: u64 = 30;

/// Writes the messages in their order until the channel or the process ends.
async fn write_all(mut pipe: ChildStdin, mut messages: mpsc::UnboundedReceiver<Outgoing>) {
    while let Some(message) = messages.recv().await {
        let line = format!("{}\n", json::stringify(&serde_json::json!(message)));
        if pipe.write_all(line.as_bytes()).await.is_err() || pipe.flush().await.is_err() {
            return;
        }
    }
}

/// Runs the process once, until it ends or the plugin is stopped.
async fn run(home: &Arc<LinesRuntime>, plugin: &Arc<Plugin>, copy: &dyn ModuleCopy) -> Result<()> {
    let command = js::script_command(&copy.root().join(&plugin.daemon.entry))?;
    let mut child = Command::new(&command.program)
        .args(&command.args)
        .current_dir(copy.root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(Error::internal("The plugin has no pipes."));
    };
    let (write, messages) = mpsc::unbounded_channel();
    let _ = write.send(Outgoing::Start {
        config: json::JsonObject::new(),
    });
    *lock(&plugin.write) = Some(write);
    *lock(&plugin.status) = LinesPluginStatus::Running;
    home.changed();
    // A broken line ends the process, like one that is too long.
    let broken = Abort::new();
    let on_line = {
        let (home, plugin, broken) = (home.clone(), plugin.clone(), broken.clone());
        move |line: &str| {
            if broken.is_aborted() {
                return;
            }
            let taken = json::parse_as(line).and_then(|message| home.accept(&plugin, message));
            if taken.is_err() {
                broken.cancel();
            }
        }
    };
    let too_long = broken.clone();
    let read = pump_lines(
        Box::new(stdout),
        LINE_MAX,
        Box::new(on_line),
        Box::new(move || too_long.cancel()),
    );
    let ended = tokio::select! {
        ended = read => ended,
        () = async { write_all(stdin, messages).await; std::future::pending::<()>().await } => Ok(()),
        reason = broken.cancelled() => Err(reason),
        reason = plugin.abort.cancelled() => Err(reason),
    };
    end_process(&mut child).await;
    ended
}

/// Keeps the process of a plugin running until the plugin is stopped. Every start works in a fresh
/// copy of the module.
pub(crate) async fn supervise(home: Arc<LinesRuntime>, plugin: Arc<Plugin>) {
    let mut failures = 0;
    while !plugin.abort.is_aborted() {
        let copy =
            home.options
                .modules
                .copy(&plugin.module, &plugin.revision, home.options.cwd.clone());
        if let Ok(copy) = copy.await {
            let _ = run(&home, &plugin, &*copy).await;
            *lock(&plugin.write) = None;
            let _ = copy.close().await;
        }
        *lock(&plugin.status) = match plugin.abort.is_aborted() {
            true => LinesPluginStatus::Stopped,
            false => LinesPluginStatus::Failed,
        };
        home.changed();
        let pause = PAUSES.get(failures).copied().unwrap_or(PAUSE_MAX);
        failures += 1;
        let _ = plugin.abort.sleep(Duration::from_secs(pause)).await;
    }
}
