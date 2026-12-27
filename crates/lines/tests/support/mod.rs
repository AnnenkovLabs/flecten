//! A whole runtime of Lines with a scripted model and a daemon made of a closure.

mod daemon;
mod pool;
mod session;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_atlas::Atlas;
use fl_atlas::lines::{Journal, Ledger};
use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_events::ToolResult;
use fl_events::command::RunCommand;
use fl_events::provider::ModelRequest;
use fl_lines::{Line, LinesRuntime, Options};
use fl_ports::testing::{ScriptedProvider, Turn, session_options, text_turn, tool_turn};
use fl_ports::{
    LinesModule, LinesModules, ModelBinder, ModelProvider, ModelStream, ModuleCopy, OnRateLimit,
    SessionOptions,
};
use fl_proto_services::lines::{LinesDevice, LinesInput, LinesMessageOrigin, LinesSettings};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};

pub use daemon::{Daemon, status};
pub use pool::Pool;

/// A panic of another holder does not make the data unusable.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The scripted model, which can also fall silent until the request is stopped.
#[derive(Clone)]
struct Model {
    script: Arc<ScriptedProvider>,
    silent: Arc<AtomicBool>,
}

impl ModelProvider for Model {
    fn id(&self) -> &str {
        self.script.id()
    }

    fn model(&self) -> &str {
        self.script.model()
    }

    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream {
        if self.silent.load(Ordering::SeqCst) {
            return stream::once(async move { Err(signal.cancelled().await) }).boxed();
        }
        self.script.stream(request, signal, on_rate_limit)
    }
}

struct Models(Model);

impl ModelBinder for Models {
    fn provider(&self, _: &HarnessConfig) -> Arc<dyn ModelProvider> {
        Arc::new(self.0.clone())
    }

    fn apply(&self, config: &HarnessConfig, options: &mut SessionOptions) {
        options.provider = Arc::new(self.0.clone());
        options.model = config.model.clone();
        options.reasoning = config.reasoning;
        options.variant = config.variant.clone();
    }
}

/// Modules as they are on disk in the folder `modules` of the profile.
#[derive(Default)]
pub struct Modules {
    pub list: Mutex<Vec<LinesModule>>,
    pub root: PathBuf,
    /// How often a copy fails before one is made.
    pub refuse: Mutex<usize>,
}

struct InPlace(PathBuf);

impl ModuleCopy for InPlace {
    fn root(&self) -> &std::path::Path {
        &self.0
    }

    fn close(&self) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

impl LinesModules for Modules {
    fn refresh(&self) -> BoxFuture<'static, Result<Vec<LinesModule>>> {
        let list = lock(&self.list).clone();
        Box::pin(async move { Ok(list) })
    }

    fn copy(
        &self,
        name: &str,
        _revision: &str,
        _cwd: PathBuf,
    ) -> BoxFuture<'static, Result<Box<dyn ModuleCopy>>> {
        let mut refuse = lock(&self.refuse);
        let copy = match *refuse {
            0 => Ok(Box::new(InPlace(self.root.join(name))) as Box<dyn ModuleCopy>),
            _ => {
                *refuse -= 1;
                Err(fl_base::Error::invalid("The module is being changed."))
            }
        };
        Box::pin(async move { copy })
    }
}

/// Everything a test looks at.
pub struct Stage {
    pub home: Arc<LinesRuntime>,
    pub model: Arc<ScriptedProvider>,
    /// Set to make every request wait until it is stopped.
    pub silent: Arc<AtomicBool>,
    pub daemon: Arc<Daemon>,
    pub pool: Arc<Pool>,
    pub modules: Arc<Modules>,
    pub pushed: Arc<Mutex<Vec<String>>>,
    /// The real path of a project folder.
    pub project: String,
    pub profile: TempDir,
}

impl Stage {
    /// A profile with one line whose model gives these answers.
    pub async fn new(turns: Vec<Turn>) -> Self {
        Self::with(turns, &[]).await
    }

    /// The same with files that were in the home of Lines before.
    pub async fn with(turns: Vec<Turn>, files: &[(&str, String)]) -> Self {
        let stage = Self::idle(turns, files);
        stage.home.init().await.unwrap();
        stage
    }

    /// The same before anything is loaded.
    pub fn idle(turns: Vec<Turn>, files: &[(&str, String)]) -> Self {
        let profile = temp_dir();
        let root = fl_base::paths::real_path(&profile).unwrap();
        let (cwd, project) = (root.join("lines"), root.join("project"));
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&cwd).unwrap();
        for (path, content) in files {
            let path = cwd.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let model = ScriptedProvider::new(turns);
        let silent = Arc::new(AtomicBool::new(false));
        let bound = Model {
            script: model.clone(),
            silent: silent.clone(),
        };
        let daemon = Arc::new(Daemon::default());
        let pool = Arc::new(Pool::default());
        let modules = Arc::new(Modules {
            root: root.join("modules"),
            ..Modules::default()
        });
        let pushed = Arc::new(Mutex::new(Vec::new()));
        let config = Arc::new(Mutex::new(Arc::new(HarnessConfig {
            lines: Some(LinesSettings {
                enabled: true,
                ..LinesSettings::default()
            }),
            ..HarnessConfig::default()
        })));
        let base = session_options(&cwd, model.clone(), session::registry(Vec::new()));
        let (told, saved) = (pushed.clone(), config.clone());
        let options = Options {
            atlas: Arc::new(Atlas::with_profile(&cwd, None, root.clone()).unwrap()),
            cwd,
            pool: pool.clone(),
            logs: Arc::new(pool::Logs),
            config: Arc::new(move || lock(&config).clone()),
            session_options: Arc::new(move |id| SessionOptions {
                session_id: Some(id.to_owned()),
                ..base.clone()
            }),
            change: Arc::new(move |settings| {
                let mut config = lock(&saved);
                *config = Arc::new(HarnessConfig {
                    lines: Some(settings),
                    ..(**config).clone()
                });
                Box::pin(async { Ok(()) })
            }),
            daemon: daemon.clone(),
            sessions: Arc::new(session::Opener),
            registry: Arc::new(|tools, _, _| session::registry(tools)),
            models: Arc::new(Models(bound)),
            modules: modules.clone(),
            secrets: Arc::new(|_| Vec::new()),
            stays_inside: Arc::new(|risk| risk == "rm-recursive"),
            emit: Arc::new(|_| {}),
            push: Arc::new(move |_, name, text, approval| {
                let asks = if approval { " (approval)" } else { "" };
                lock(&told).push(format!("{name}: {text}{asks}"));
            }),
        };
        let home = LinesRuntime::new(options).unwrap();
        pool.serve(&home);
        Self {
            home,
            model,
            silent,
            daemon,
            pool,
            modules,
            pushed,
            project: project.to_string_lossy().into_owned(),
            profile,
        }
    }

    pub fn line(&self) -> Arc<Line> {
        self.home.first().unwrap()
    }

    /// Sends a message from the desktop and waits for the turn.
    pub async fn say(&self, line: &Arc<Line>, prompt: &str) {
        let run = RunCommand {
            prompt: prompt.to_owned(),
            ..RunCommand::default()
        };
        line.person(run, desktop(), None).await.unwrap();
    }

    /// The last result of the call with this id.
    pub fn result(&self, id: &str) -> Option<ToolResult> {
        self.pool.result(id)
    }

    /// Lets the schedule, which looks once a minute, look now.
    pub async fn minute(&self) {
        self.pass(Duration::from_secs(61)).await;
    }

    /// Less than a minute does not reach the jobs of the clock, which run by the time of the day.
    pub async fn pass(&self, time: Duration) {
        tokio::time::sleep(Duration::from_millis(20)).await;
        tokio::time::pause();
        tokio::time::advance(time).await;
        tokio::time::resume();
    }

    /// Everything the model has read so far.
    pub fn seen(&self) -> String {
        let requests = self.model.requests();
        let messages = requests.iter().flat_map(|request| request.messages.iter());
        let texts: Vec<_> = messages.map(|message| message.content()).collect();
        texts.join("\n")
    }

    pub async fn end(self) {
        self.home.stop().await.unwrap();
    }
}

pub fn desktop() -> LinesMessageOrigin {
    LinesMessageOrigin {
        device: LinesDevice::Desktop,
        input: LinesInput::Text,
        voice_share: None,
        channel: None,
        react_to: None,
    }
}

/// The row of the journal that `wanted` picks, newest first.
pub fn row(line: &Line, wanted: impl Fn(&Journal) -> bool) -> Option<Journal> {
    let book: MutexGuard<'_, Ledger> = lock(&line.book);
    book.journal.iter().rev().find(|row| wanted(row)).cloned()
}

/// An answer that calls one tool with this id.
pub fn call(id: &str, name: &str, args: Value) -> Turn {
    let mut turn = tool_turn(0, &[(name, args)]);
    for event in &mut turn {
        if let Ok(fl_events::provider::ModelEvent::ToolCall { id: own, .. }) = event {
            *own = id.to_owned();
        }
    }
    turn
}

/// An answer that says `id` and ends the turn.
pub fn say(id: &str, threads: &[&str]) -> Turn {
    call(
        id,
        "say",
        json!({ "text": id, "threads": threads, "done": true }),
    )
}

pub fn gate(act: bool) -> Turn {
    text_turn(&json!({ "act": act, "reason": "gate decision" }).to_string())
}

/// Waits until `ready` is true; fails the test after ten seconds.
pub async fn until(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..1000 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("Waited too long: {what}");
}
