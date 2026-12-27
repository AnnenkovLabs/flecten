//! Opening the project for its windows, from the settings to the first status.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;

use fl_app_config::ResumedSessions;
use fl_base::{Error, Result, env, memory, task, time};
use fl_observability::{MigrationResult, StartupMetrics, TelemetryOptions, TelemetryRuntime};
use fl_orchestration::{PeerDeps, PeerService, ScheduleOptions, ScheduleService};
use fl_policy::{Hold, is_held};
use fl_ports::{CommandBus as _, Peers, refusal_of};
use fl_prompt::startup_repo_map;
use serde_json::json;

use super::SidecarArgs;
use super::browser::relay;
use super::events::{follow, lines_changed, lines_push};
use super::facts::Facts;
use super::output::Output;
use super::running::{AgentCommands, Sidecar, start};
use super::storage_gate::StorageGate;
use crate::commands::{RunContext, RunFailed, Runtime, command_table};
use crate::ports::code_symbols::SourceSymbols;
use crate::service::{AppOptions, AppService, LinesOutput};

/// How the process came up so far.
pub(super) struct Boot {
    pub started: Instant,
    /// How long the old storage took to move, when it had to.
    pub migration_ms: Option<f64>,
}

type Opened = Arc<OnceLock<Weak<Sidecar>>>;

fn app_options(args: &SidecarArgs, output: &Arc<Output>, opened: &Opened) -> AppOptions {
    let on_browser = relay(output.clone(), opened.clone());
    let (changed, push, opened) = (output.clone(), output.clone(), opened.clone());
    AppOptions {
        project_root: (!args.projectless).then(|| args.cwd.clone()),
        on_refresh: Arc::new(move || {
            if let Some(sidecar) = opened.get().and_then(Weak::upgrade) {
                task::spawn("refresh", Box::pin(async move { sidecar.ready().await }));
            }
        }),
        lines: LinesOutput {
            changed: Arc::new(move |state| changed.broadcast(&lines_changed(state))),
            push: Arc::new(move |id, name, text, approval| {
                push.local(&lines_push(id, name, text, approval));
            }),
        },
        on_browser,
        ..AppOptions::new(args.cwd.clone())
    }
}

/// Chats that work side by side, where a person can open them.
fn peers(app: &AppService) -> Option<Arc<dyn Peers>> {
    app.led.as_ref()?;
    let peers: Arc<dyn Peers> = Arc::new(PeerService::new(PeerDeps {
        cwd: app.cwd().to_owned(),
        pool: app.pool.clone(),
        logs: app.logs().clone(),
        planning: Arc::new(|chat| is_held(chat, Hold::Plan)),
    }));
    app.agent_host.set_peers(peers.clone());
    Some(peers)
}

/// The schedules of the project. The home of Lines has its own watches.
fn schedules(app: &AppService, output: &Arc<Output>) -> Option<Arc<ScheduleService>> {
    if app.lines.is_some() {
        return None;
    }
    let (config, state, output) = (app.state.config.clone(), app.state.clone(), output.clone());
    let schedules = ScheduleService::new(ScheduleOptions {
        cwd: app.cwd().to_owned(),
        config: Arc::new(move || config.get()),
        pool: app.pool.clone(),
        models: Arc::new(app.state.models.clone()),
        names: app.small_tasks.clone(),
        trusted: Arc::new(move || state.trusted()),
        broadcast: Arc::new(move |message| output.broadcast(&message)),
        clock: Arc::new(time::now_ms),
    });
    app.agent_host.set_monitors(schedules.clone());
    Some(schedules)
}

fn telemetry(app: &Arc<AppService>, facts: Arc<Facts>, boot: &Boot) -> Arc<TelemetryRuntime> {
    let telemetry = Arc::new(TelemetryRuntime::new(TelemetryOptions {
        cwd: app.cwd().to_owned(),
        source: facts,
        env: None,
        flush_interval: None,
    }));
    telemetry.init();
    let watching = Arc::downgrade(&telemetry);
    task::log_panics_to(Box::new(move |name, message| {
        if let Some(telemetry) = watching.upgrade() {
            let error = Error::internal(format!("{name}: {message}"));
            // Not a watched task: a report that panics must not cause the next one.
            tokio::spawn(async move { telemetry.record_crash(&error).await });
        }
    }));
    if let Some(duration_ms) = boot.migration_ms {
        telemetry.record_migration(MigrationResult {
            ok: true,
            duration_ms,
            error: None,
        });
    }
    telemetry
}

fn run_failed(telemetry: &Arc<TelemetryRuntime>, output: &Arc<Output>) -> RunFailed {
    let (telemetry, output) = (telemetry.clone(), output.clone());
    Arc::new(move |error: Error, context: RunContext| {
        telemetry.capture(
            "run.error",
            json!({ "code": "run_failed", "role": "single" }),
        );
        let code = refusal_of(&error).map_or("run_failed", |refusal| refusal.code.as_str());
        let mut message = json!({ "type": "error", "code": code, "message": error.to_string() });
        if let Some(id) = context.session_id {
            message["sessionId"] = id.into();
        }
        if let Some(id) = context.client_id {
            message["clientId"] = id.into();
        }
        output.broadcast(&message);
    })
}

impl Sidecar {
    /// Opens the project and starts to go on with what the last process left.
    pub async fn open(
        args: &SidecarArgs,
        output: &Arc<Output>,
        gate: Arc<StorageGate>,
        boot: Boot,
    ) -> Result<Arc<Self>> {
        let opened = Opened::default();
        let app = AppService::open(app_options(args, output, &opened)).await?;
        app.diagnostics.monitor_panics();
        if let Some(home) = &app.lines {
            let diagnostics = app.diagnostics.clone();
            home.runtime
                .record_to(move |event| diagnostics.record(event));
        }
        let facts = Facts::read(&app)?;
        let telemetry = telemetry(&app, facts.clone(), &boot);
        let recorded = {
            let (diagnostics, telemetry) = (app.diagnostics.clone(), telemetry.clone());
            app.pool.subscribe(Arc::new(move |event| {
                diagnostics.record(event);
                telemetry.record_event(event);
            }))
        };
        let mut subscriptions = follow(&app, output);
        subscriptions.push(recorded);
        let runtime = Arc::new(Runtime {
            peers: peers(&app),
            schedules: schedules(&app, output),
            run_failed: run_failed(&telemetry, output),
            telemetry,
            app,
        });
        let sidecar = Arc::new(Self {
            table: command_table(runtime.clone())?,
            runtime,
            output: output.clone(),
            gate,
            facts,
            subscriptions: Mutex::new(subscriptions),
            recovering: AtomicBool::new(true),
            in_flight: AtomicUsize::new(0),
        });
        let _ = opened.set(Arc::downgrade(&sidecar));
        let commands = AgentCommands(Arc::downgrade(&sidecar));
        let attached = sidecar.runtime.app.agent_host.attach(Arc::new(commands));
        sidecar.keep(attached);
        // It notes at once which chats it looks at, before a command can touch one.
        start("recovery", Box::pin(sidecar.clone().recover(boot)));
        Ok(sidecar)
    }

    fn keep(&self, subscription: fl_ports::Subscription) {
        let mut subscriptions = self
            .subscriptions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        subscriptions.push(subscription);
    }

    /// Goes on with interrupted chats; only then schedules may start runs of their own.
    async fn recover(self: Arc<Self>, boot: Boot) {
        let app = &self.runtime.app;
        let found = match &app.lines {
            Some(_) => ResumedSessions::default(),
            None => app.resume_interrupted().await.unwrap_or_default(),
        };
        self.recovering.store(false, Ordering::SeqCst);
        memory::give_back();
        if let Some(schedules) = &self.runtime.schedules {
            schedules.start();
        }
        self.telemetry().record_startup(StartupMetrics {
            startup_ms: boot.started.elapsed().as_secs_f64() * 1_000.0,
            electron_startup_ms: shell_startup_ms(),
            migration_needed: boot.migration_ms.is_some(),
            interrupted_runs_count: found.interrupted.len() as u64,
            resumed_runs_count: found.resumed.len() as u64,
        });
        if !found.interrupted.is_empty() {
            self.output.broadcast(&json!({
                "type": "sessions.interrupted",
                "interrupted": found.interrupted,
                "resumed": found.resumed,
            }));
        }
    }

    /// Work that the first status does not wait for.
    pub fn warm_up(&self, projectless: bool) {
        let app = &self.runtime.app;
        if let Some(home) = &app.lines {
            home.runtime.start();
        } else if !projectless && env::text("FLECTEN_NO_REPO_MAP").as_deref() != Some("1") {
            repo_map(app.cwd());
        }
    }
}

fn repo_map(cwd: &Path) {
    let map = startup_repo_map(cwd, Some(Arc::new(SourceSymbols)), time::now_ms());
    task::spawn("repo map", Box::pin(async move { drop(map.await) }));
}

/// How long ago the shell began to start, when it says so.
fn shell_startup_ms() -> Option<f64> {
    let launched: f64 = env::product("LAUNCH_TS")?.trim().parse().ok()?;
    #[allow(clippy::cast_precision_loss, reason = "a time in milliseconds fits")]
    let now = time::now_ms() as f64;
    (launched.is_finite() && launched > 0.0).then(|| (now - launched).max(0.0))
}
