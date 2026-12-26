use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fl_base::process::{Liveness, liveness};
use fl_exec::{SandboxKind, TerminalManager, default_terminal_settings, detect_sandbox};
use fl_ports::{OsSandbox, TerminalSettings, Terminals, TerminalsEvent};

/// Long enough for a busy machine; a test that passes never waits for it.
const PATIENCE: Duration = Duration::from_secs(20);

pub fn manager(change: impl FnOnce(&mut TerminalSettings)) -> TerminalManager {
    let mut settings = default_terminal_settings();
    settings.job_wait = PATIENCE;
    change(&mut settings);
    TerminalManager::new(settings)
}

/// The names and ids of the events, in their order.
pub fn record(manager: &TerminalManager) -> Arc<Mutex<Vec<String>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let subscription = manager.on_event(Arc::new(move |event| {
        log.lock().unwrap().push(match event {
            TerminalsEvent::JobStarted { job } => format!("started {}", job.id),
            TerminalsEvent::JobCompleted { job, notify, extra } => {
                let extra = extra.as_ref().map_or(0, |extra| extra.len());
                format!("completed {} {notify} {extra}", job.id)
            }
            TerminalsEvent::SessionCreated { session, title } => {
                format!("created {} {title:?}", session.id())
            }
            TerminalsEvent::SessionClosed { id } => format!("closed {id}"),
        });
    }));
    subscription.forget();
    seen
}

pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn until_dead(pid: u32) {
    until("the end of a process", || !alive(pid)).await;
}

pub fn alive(pid: u32) -> bool {
    liveness(pid, None) != Liveness::Dead
}

/// The number after `label` in `text`.
pub fn number_after(text: &str, label: &str) -> Option<u32> {
    text.split(label).skip(1).find_map(|rest| {
        let digits = rest.split(|letter: char| !letter.is_ascii_digit()).next()?;
        digits.parse().ok()
    })
}

/// Confinement that lets a command write only in `folder`; nothing where the system has none.
pub fn confinement(folder: &Path) -> Option<OsSandbox> {
    if detect_sandbox().kind == SandboxKind::None {
        eprintln!("skipped: this system cannot confine a process");
        return None;
    }
    Some(OsSandbox {
        enabled: true,
        workspace_root: folder.to_owned(),
        writable_paths: vec![folder.to_owned()],
        env_allowlist: vec!["PATH".to_owned(), "HOME".to_owned()],
        ..OsSandbox::default()
    })
}
