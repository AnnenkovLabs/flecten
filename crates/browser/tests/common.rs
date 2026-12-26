//! A runtime's browsers over a vault of its own, and a small web site.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{Uri, header};
use axum::response::{Html, IntoResponse};
use fl_base::testing::{TempDir, temp_dir};
use fl_base::time::now_ms;
use fl_base::{Abort, Error, Result};
use fl_browser::{
    AskedLogin, BrowserEvent, BrowserLimits, BrowserOptions, BrowserReply, BrowserService,
    BrowserView, CallOptions, GuardedCall, OpenRequest, OpenedBy,
};
use fl_browser_vault::{Host, ImportedPassword, Library, System, installed_browser};
use fl_events::ToolResult;
use fl_proto_services::browser::{LoginDraft, LoginItem};
use fl_proto_services::browser_extensions::BrowserMode;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, SemaphorePermit};

/// Each test has a Chrome of its own.
static CHROMES: Semaphore = Semaphore::const_new(ALL as usize);
const ALL: u32 = 3;

pub struct Bench {
    pub service: Arc<BrowserService>,
    pub events: Arc<Mutex<Vec<BrowserEvent>>>,
    /// The site; `*.localhost` leads there too.
    pub port: u16,
    /// Requests of the pages: path and cookies.
    pub hits: Hits,
    /// What the person was asked to approve, and their answer.
    pub asked: Arc<Mutex<Vec<AskedLogin>>>,
    pub allowed: Arc<Mutex<bool>>,
    pub dir: TempDir,
    _chrome: SemaphorePermit<'static>,
}

type Hits = Arc<Mutex<Vec<(String, String)>>>;
type Pages = Arc<HashMap<&'static str, &'static str>>;

async fn page(
    State((pages, hits)): State<(Pages, Hits)>,
    headers: axum::http::HeaderMap,
    uri: Uri,
) -> impl IntoResponse {
    let cookies = headers.get(header::COOKIE);
    let cookies = cookies.and_then(|value| value.to_str().ok()).unwrap_or("");
    hits.lock()
        .unwrap()
        .push((uri.path().into(), cookies.into()));
    let set = uri.query().filter(|query| query.starts_with("cookie="));
    let set = set.map(|query| format!("{}; Max-Age=9000; Path=/", &query[7..]));
    let html = pages
        .get(uri.path())
        .copied()
        .unwrap_or("<title>Empty</title>");
    let html = Html(html.to_owned());
    match set {
        Some(set) => ([(header::SET_COOKIE, set)], html).into_response(),
        None => html.into_response(),
    }
}

/// A vault that keeps its key in a file and starts no program.
pub fn library(dir: &Path) -> Library {
    let env = |name: &str| (name == "FLECTEN_SECRET_BACKEND").then(|| "file".to_owned());
    let host = Host {
        home: dir.to_owned(),
        system: System::Linux,
        env: Arc::new(env),
        run: Arc::new(|call, _| panic!("{} was started", call.program)),
        now: Arc::new(now_ms),
    };
    Library::new(dir, host)
}

/// A bench while no other test has a browser.
pub async fn bench_alone(
    pages: &[(&'static str, &'static str)],
    change: impl FnOnce(&mut BrowserOptions),
) -> Option<Bench> {
    set_up(pages, change, ALL).await
}

/// Nothing where this machine has no Chrome.
pub async fn bench(pages: &[(&'static str, &'static str)]) -> Option<Bench> {
    bench_with(pages, |_| {}).await
}

pub async fn bench_with(
    pages: &[(&'static str, &'static str)],
    change: impl FnOnce(&mut BrowserOptions),
) -> Option<Bench> {
    set_up(pages, change, 1).await
}

async fn set_up(
    pages: &[(&'static str, &'static str)],
    change: impl FnOnce(&mut BrowserOptions),
    share: u32,
) -> Option<Bench> {
    installed_browser()?;
    let chrome = CHROMES.acquire_many(share).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Hits::default();
    let pages: Pages = Arc::new(pages.iter().copied().collect());
    let app = Router::new()
        .fallback(page)
        .with_state((pages, Arc::clone(&hits)));
    tokio::spawn(async move { axum::serve(listener, app).await });
    let dir = temp_dir();
    let events = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&events);
    let emit = Arc::new(move |event| told.lock().unwrap().push(event));
    let mut options = BrowserOptions::new(library(&dir), dir.to_path_buf(), emit);
    options.limits = BrowserLimits {
        chat: Duration::from_secs(600),
        helper: Duration::from_secs(600),
    };
    change(&mut options);
    Some(Bench {
        service: BrowserService::new(options),
        events,
        port,
        hits,
        asked: Arc::default(),
        allowed: Arc::new(Mutex::new(true)),
        dir,
        _chrome: chrome,
    })
}

pub fn request(url: Option<String>) -> OpenRequest {
    OpenRequest {
        mode: BrowserMode::Devtools,
        url,
        opened_by: OpenedBy::Agent,
        extensions: true,
        profile: None,
    }
}

impl Bench {
    pub fn at(&self, host: &str, path: &str) -> String {
        format!("http://{host}:{}{path}", self.port)
    }

    pub fn url(&self, path: &str) -> String {
        self.at("127.0.0.1", path)
    }

    pub async fn open(&self, chat: &str, url: String) -> BrowserReply {
        self.open_with(chat, request(Some(url))).await.unwrap()
    }

    pub async fn open_with(&self, chat: &str, request: OpenRequest) -> Result<BrowserReply> {
        let opened = self.service.open(chat, request, &Abort::new());
        opened.await
    }

    pub fn options(&self) -> CallOptions {
        let (asked, allowed) = (Arc::clone(&self.asked), Arc::clone(&self.allowed));
        CallOptions {
            folder: self.dir.join("files"),
            alive: None,
            approve: Some(Arc::new(move |login| {
                asked.lock().unwrap().push(login);
                let allowed = *allowed.lock().unwrap();
                Box::pin(async move {
                    allowed
                        .then_some(())
                        .ok_or_else(|| Error::invalid("The person said no."))
                })
            })),
        }
    }

    pub async fn call(&self, chat: &str, name: &str, args: Value) -> Result<BrowserReply> {
        let options = self.options();
        let call = self.service.call(chat, name, args, &Abort::new(), options);
        call.await
    }

    pub async fn go(&self, chat: &str, url: String) {
        let reply = self.call(chat, "go", json!({ "url": url })).await.unwrap();
        assert!(reply.ok, "{reply:?}");
    }

    /// The outline of the page.
    pub async fn look(&self, chat: &str) -> String {
        self.call(chat, "look", json!({})).await.unwrap().text
    }

    /// What the code returns in the page, as JSON.
    pub async fn script(&self, chat: &str, code: &str) -> String {
        let args = json!({ "code": code });
        let options = self.options();
        let reply = self
            .service
            .devtools(chat, "script", args, &Abort::new(), options);
        let text = reply.await.unwrap().text;
        let value = text.strip_prefix("Returned:\n```json\n");
        let value = value.and_then(|value| value.strip_suffix("\n```"));
        value.unwrap_or(&text).to_owned()
    }

    pub async fn pane(&self, chat: &str, mut command: Value) -> Value {
        command["sessionId"] = json!(chat);
        let done = self.service.pane(chat, command, &Abort::new());
        done.await.unwrap()
    }

    pub fn state(&self, chat: &str) -> Value {
        let state = self.service.state(chat);
        state.map(|state| (*state).clone()).unwrap_or_default()
    }

    pub fn view(&self, chat: &str) -> BrowserView {
        self.service.view(chat).unwrap()
    }

    /// A tool call as the tool layer makes it; the picture of a drawing is told by its size.
    pub fn guarded(&self, chat: &str, tool: &str, args: Value) -> GuardedCall {
        GuardedCall {
            session_id: chat.into(),
            tool: tool.into(),
            args,
            signal: Abort::new(),
            alive: Arc::new(|| {}),
            folder: self.dir.join("files"),
            save_to: None,
            show: Arc::new(|mut result: ToolResult, picture: Vec<u8>| {
                result.trailer = Some(format!("picture of {} bytes", picture.len()));
                Box::pin(async move { Ok(result) })
            }),
        }
    }

    /// Saves a login that the agent may use as `use_` says.
    pub async fn save(&self, site: &str, use_: &str, more: Value) -> LoginItem {
        let mut draft = json!({ "title": site, "sites": [site], "username": "ann", "use": use_ });
        for (name, value) in more.as_object().unwrap() {
            draft[name] = value.clone();
        }
        let draft: LoginDraft = serde_json::from_value(draft).unwrap();
        self.service.vault.save_login(draft).await.unwrap()
    }

    pub async fn dispose(self) {
        self.service.dispose().await;
    }
}

pub fn password(site: &str, username: &str, password: &str) -> ImportedPassword {
    ImportedPassword {
        site: site.into(),
        username: username.into(),
        password: password.into(),
        ..ImportedPassword::default()
    }
}

/// The ref of the element that a line of the outline describes.
pub fn element(outline: &str, line: &str) -> String {
    let at = outline.find(&format!("{line} [")).expect(line);
    let rest = &outline[at..];
    let start = rest.find("[ref=").unwrap() + 5;
    rest[start..].split(']').next().unwrap().to_owned()
}

/// Waits until something is so, for 15 seconds at most.
pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..300 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} did not happen");
}

/// The helper of a test that runs alone, then every process below it.
pub fn helper_processes() -> Vec<u32> {
    let mut parents = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let stat = std::fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
        // The name in brackets may hold anything.
        let rest = stat.rsplit(')').next().unwrap_or_default();
        if let Some(parent) = rest
            .split_whitespace()
            .nth(1)
            .and_then(|id| id.parse().ok())
        {
            let line = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
            parents.push((pid, parent, String::from_utf8_lossy(&line).into_owned()));
        }
    }
    let own = std::process::id();
    let helper =
        |(_, parent, line): &&(u32, u32, String)| *parent == own && line.contains("--browser-host");
    let mut found: Vec<u32> = parents.iter().filter(helper).map(|entry| entry.0).collect();
    let mut at = 0;
    while at < found.len() {
        let parent = found[at];
        let below = parents.iter().filter(|entry| entry.1 == parent);
        found.extend(below.map(|entry| entry.0));
        at += 1;
    }
    found
}

pub fn is_running(pid: u32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let state = stat
        .rsplit(')')
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .next();
    state.is_some_and(|state| state != 'Z')
}
