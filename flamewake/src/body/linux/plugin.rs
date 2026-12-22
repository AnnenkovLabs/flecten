//! Hyprland's two sockets: requests (the plugin's `flamewake ...` and Hyprland's own `j/...`) and events.

use crate::body::{BodyEvent, Refused};
use futures_channel::mpsc::UnboundedSender;
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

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
    pub fn raw(&self, line: &str) -> std::io::Result<String> {
        let mut socket = UnixStream::connect(&self.request)?;
        socket.write_all(line.as_bytes())?;
        let mut answer = String::new();
        socket.read_to_string(&mut answer)?;
        Ok(answer)
    }

    /// A plugin request: `ok` or data, or the reason it was refused.
    pub fn ask(&self, line: &str) -> Result<String, Refused> {
        let answer = self.raw(&format!("flamewake {line}")).map_err(|_| Refused::Unsupported)?;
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
            let answer = self.ask(line)?;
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

    pub fn monitors(&self) -> Vec<Monitor> {
        self.json("monitors").unwrap_or_default()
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
