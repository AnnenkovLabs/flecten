//! Hyprland's two sockets: requests (the plugin's `flamewake ...` and Hyprland's own `j/...`) and events.

use crate::body::{BodyEvent, Rect, Refused};
use compio::io::{AsyncReadExt, AsyncWriteExt};
use futures_channel::mpsc::UnboundedSender;
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// A request that takes longer is given up: a hung compositor must not hold the agent, and "Stop" with it.
const LIMIT: Duration = Duration::from_secs(2);

pub struct Plugin {
    request: PathBuf,
    events: PathBuf,
}

#[derive(Deserialize)]
pub struct Monitor {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub focused: bool,
    /// The `wl_output` transform: odd ones stand the picture on its side.
    #[serde(default)]
    pub transform: u8,
}

impl Monitor {
    /// What it covers of the desktop. Hyprland reports the size of the mode, not of the turned picture.
    pub fn area(&self) -> Rect {
        let (w, h) = (self.width / self.scale, self.height / self.scale);
        let (w, h) = if self.transform % 2 == 1 { (h, w) } else { (w, h) };
        Rect { x: self.x, y: self.y, w, h }
    }
}

#[derive(Deserialize)]
pub struct Bind {
    pub mouse: bool,
    pub catch_all: bool,
    pub modmask: u32,
    pub key: String,
    pub description: String,
    pub dispatcher: String,
    pub arg: String,
}

impl Plugin {
    /// Where Hyprland listens. Does not ask anything.
    pub fn locate() -> Result<Self, String> {
        let var = |name: &str| std::env::var(name).map_err(|_| "Hyprland is not running: its environment variables are not set.".to_string());
        let dir: PathBuf = [var("XDG_RUNTIME_DIR")?, "hypr".into(), var("HYPRLAND_INSTANCE_SIGNATURE")?].iter().collect();
        Ok(Plugin { request: dir.join(".socket.sock"), events: dir.join(".socket2.sock") })
    }

    /// The plugin is loaded and speaks the version this program knows.
    pub fn is_loaded(&self) -> bool {
        self.raw("flamewake hello").is_ok_and(|a| a == "flamewake 4")
    }

    /// The plugin of an earlier version of this program is loaded.
    pub fn is_older(&self) -> bool {
        self.raw("flamewake hello").is_ok_and(|a| a != "flamewake 4" && a.starts_with("flamewake "))
    }

    /// One request on its own connection. Hyprland answers and closes.
    /// Blocks: only for the start and the setup, where loading the plugin may take a moment.
    pub fn raw(&self, line: &str) -> std::io::Result<String> {
        let mut socket = UnixStream::connect(&self.request)?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        socket.set_write_timeout(Some(Duration::from_secs(5)))?;
        socket.write_all(line.as_bytes())?;
        let mut answer = String::new();
        socket.read_to_string(&mut answer)?;
        Ok(answer)
    }

    /// Like `raw`, without blocking the thread of the agent, and given up after `LIMIT`.
    async fn answer(&self, line: String) -> Result<String, Refused> {
        let talk = async {
            let mut socket = compio::net::UnixStream::connect(&self.request).await?;
            socket.write_all(line.into_bytes()).await.0?;
            let compio::buf::BufResult(read, answer) = socket.read_to_end(Vec::new()).await;
            read.map(|_| answer)
        };
        let answer = compio::time::timeout(LIMIT, talk).await.map_err(|_| Refused::NoAnswer)?.map_err(|_| Refused::Unsupported)?;
        Ok(String::from_utf8_lossy(&answer).into_owned())
    }

    /// A plugin request: `ok` or data, or the reason it was refused.
    pub async fn ask(&self, line: &str) -> Result<String, Refused> {
        let answer = self.answer(format!("flamewake {line}")).await?;
        match answer.strip_prefix("refused ") {
            None => Ok(answer),
            Some("busy") => Err(Refused::UserBusy),
            Some("gone") => Err(Refused::Gone),
            Some("moved") => Err(Refused::Moved),
            Some("locked") => Err(Refused::Locked),
            Some(_) => Err(Refused::Unsupported),
        }
    }

    /// Like `ask`, but an answer `later` (an X11 program is still reading the keymap) is asked again after 50 ms, at most 40 times.
    pub async fn ask_again(&self, line: &str) -> Result<String, Refused> {
        for _ in 0..40 {
            let answer = self.ask(line).await?;
            if answer != "later" {
                return Ok(answer);
            }
            compio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        Err(Refused::Unsupported)
    }

    /// Hyprland's own JSON, such as `monitors` or `binds`.
    pub fn json<T: for<'a> Deserialize<'a>>(&self, what: &str) -> Option<T> {
        sonic_rs::from_str(&self.raw(&format!("j/{what}")).ok()?).ok()
    }

    pub async fn monitors(&self) -> Result<Vec<Monitor>, Refused> {
        sonic_rs::from_str(&self.answer("j/monitors".into()).await?).map_err(|_| Refused::Unsupported)
    }

    /// Plain thread on the event socket. When the socket closes, the desktop is gone.
    pub fn listen(&self, events: UnboundedSender<BodyEvent>) -> Result<(), String> {
        let socket = UnixStream::connect(&self.events).map_err(|e| format!("Cannot connect to Hyprland events: {e}"))?;
        std::thread::spawn(move || {
            for line in BufReader::new(socket).lines() {
                let Ok(line) = line else { break };
                let event = match line.strip_prefix("flamewake>>") {
                    Some("stop") => BodyEvent::Stop,
                    Some("talk,1") => BodyEvent::Talk(true),
                    Some("talk,0") => BodyEvent::Talk(false),
                    Some("locked,1") => BodyEvent::Locked(true),
                    Some("locked,0") => BodyEvent::Locked(false),
                    _ => continue,
                };
                if events.unbounded_send(event).is_err() {
                    return;
                }
            }
            let _ = events.unbounded_send(BodyEvent::Lost);
        });
        Ok(())
    }
}

pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[test]
fn a_hung_compositor_is_a_refusal() {
    let path = std::env::temp_dir().join(format!("flamewake-hung-{:x}.sock", rand::random::<u64>()));
    // It takes the connection into its queue and never answers.
    let hung = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let plugin = Plugin { request: path.clone(), events: path.clone() };
    let answer = compio::runtime::Runtime::new().unwrap().block_on(plugin.ask("windows"));
    drop(hung);
    std::fs::remove_file(path).unwrap();
    assert_eq!(answer, Err(Refused::NoAnswer));
}
