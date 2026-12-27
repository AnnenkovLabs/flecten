//! JSON lines between the daemon and the soul. See docs/ROOM.md.

use crate::{pen::Lang, words::{Word, say}};
use futures_channel::mpsc::UnboundedReceiver;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{
    io::{self, BufRead, Read, Seek, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    thread,
    time::Duration,
};

/// Core to page.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Tell {
    Hello { system: &'static str, version: &'static str, settings: serde_json::Value, mics: Vec<String>, needs: Vec<&'static str> },
    State { state: &'static str, text: String },
    Level { value: f32 },
    Heard { firm: String, loose: String, done: bool },
    /// Recognition cannot keep up, the microphone was closed.
    Behind,
    Said { id: u64, text: String, kind: &'static str, at: u64,
        #[serde(skip_serializing_if = "Option::is_none")] from: Option<String> },
    Act { said: u64, id: String, text: String, state: &'static str, why: String },
    Answer { said: u64, text: String },
    Fuse { text: String, left: f32, total: f32 },
    Notes { items: Vec<String> },
    Spent { hour: f64, limit: f64 },
    Check { what: String, ok: bool, text: String, progress: f32 },
    Study { text: String },
    Show,
    Pass { id: String, to: String, text: String },
    /// The raw text keeps the fields of the tools in their order, which the model follows.
    Think { id: String, provider: String, model: String, messages: Box<RawValue>, tools: Box<RawValue>,
        effort: &'static str, max_tokens: u32 },
    Unthink { id: String },
    Finished { task: String, ok: bool, text: String },
}

/// Page to core.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Ask {
    Ready,
    Say { text: String },
    Talk { on: bool },
    Stop,
    Clear,
    Note { old: String, new: String },
    Set { name: String, value: serde_json::Value },
    Check { what: String },
    Fix { what: String },
    CancelDownload,
    Study,
    Home { on: bool },
    Flecten { lines: Vec<String>, projects: Vec<String> },
    Passed { id: String, ok: bool, text: String },
    Told { from: String, text: String },
    Task { id: String, from: String, text: String },
    Drop { id: String },
    Thought { id: String, #[serde(default)] text: Option<String>, #[serde(default)] call: Option<ThoughtCall> },
    ThoughtEnd { id: String, error: Option<String>, refused: bool, prompt_tokens: u32, usd: f64 },
    Quit,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ThoughtCall {
    pub index: usize,
    pub name: Option<String>,
    pub args: String,
}

impl Ask {
    fn valid(&self) -> bool {
        let need = |what: &str| matches!(what, "key" | "ears" | "plugin" | "accessibility" | "screen" | "microphone");
        match self {
            Self::Say { text } => (1..=8000).contains(&text.encode_utf16().count()),
            Self::Set { name, .. } => matches!(name.as_str(), "key" | "model" | "lang" | "usd_per_hour" | "private" | "terms" | "talk_key" | "mic" | "calm" | "met"),
            Self::Check { what } => what == "all" || need(what),
            Self::Fix { what } => need(what),
            _ => true,
        }
    }
}

#[derive(Clone)]
pub struct Room;

impl Room {
    pub fn tell(&self, what: Tell) {
        let line = serde_json::to_string(&what).unwrap();
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    }

    pub fn show(&self) { self.tell(Tell::Show) }

    pub fn end(&self) {
        #[cfg(target_os = "macos")]
        dispatch2::DispatchQueue::main().exec_async(|| objc2_core_foundation::CFRunLoop::main().unwrap().stop());
    }
}

fn instance(lang: Lang) -> (TcpListener, String) {
    let mut options = std::fs::File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.read(true).write(true).create(true)
        .open(crate::settings::data().join("running")).unwrap();
    file.lock().unwrap();
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let mut old = String::new();
    file.read_to_string(&mut old).unwrap();
    if let Some((port, token)) = old.trim().split_once(' ')
        && let Ok(port) = port.parse::<u16>()
        && let Ok(mut stream) = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
    {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let mut reply = [0; 2];
        if writeln!(stream, "{token} show").is_ok()
            && stream.read_exact(&mut reply).is_ok() && reply == *b"ok"
        {
            Room.tell(Tell::State { state: "needs", text: say(lang, Word::Running).into() });
            std::process::exit(3);
        }
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let token = format!("{:032x}", rand::random::<u128>());
    file.rewind().unwrap();
    file.set_len(0).unwrap();
    writeln!(file, "{} {token}", listener.local_addr().unwrap().port()).unwrap();
    (listener, token)
}

pub fn run(lang: Lang, soul: impl FnOnce(Room, UnboundedReceiver<Ask>) + Send + 'static) {
    let (listener, token) = instance(lang);
    thread::spawn(move || {
        let show = format!("{token} show\n");
        let mut buf = vec![0; show.len()];
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            if stream.read_exact(&mut buf).is_ok() && buf == show.as_bytes() {
                let _ = stream.write_all(b"ok");
                Room.show();
            }
        }
    });

    let (asks, receiver) = futures_channel::mpsc::unbounded();
    thread::spawn(move || {
        for line in io::stdin().lock().split(b'\n').map_while(Result::ok) {
            match serde_json::from_slice::<Ask>(&line) {
                Ok(ask) if ask.valid() => {
                    if asks.unbounded_send(ask).is_err() { return }
                }
                _ => eprintln!("Flamewake ignored an invalid Ask."),
            }
        }
        let _ = asks.unbounded_send(Ask::Quit);
    });

    #[cfg(target_os = "macos")]
    let _app = objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    let worker = thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| soul(Room, receiver)));
        Room.end();
        if result.is_err() { std::process::exit(1) }
    });
    #[cfg(target_os = "macos")]
    objc2_core_foundation::CFRunLoop::run();
    worker.join().unwrap();
}
