use super::*;
use awake::Awake;
use futures_channel::mpsc::UnboundedSender;
use futures_channel::oneshot;
use plugin::{Plugin, base64};
use std::cell::{Cell, RefCell};
use std::sync::mpsc;

mod awake;
mod capture;
mod glass;
mod keys;
mod mic;
mod plugin;
mod setup;
mod shm;
mod shortcuts;

pub use mic::Mic;
pub use setup::{fix, needs};

pub struct Body {
    plugin: Plugin,
    capture: mpsc::Sender<capture::Request>,
    /// Name, area and scale of the monitor that had the user's focus at start.
    output: String,
    screen: (Rect, f64),
    /// Modifiers the agent holds, as the chord mask of the plugin.
    held: Cell<u8>,
    /// Meta went down and no other key since: letting it go is a shortcut of its own.
    alone: Cell<bool>,
    /// Modifier keys that were really sent to a window.
    sent: RefCell<Vec<u16>>,
    awake: RefCell<Option<Awake>>,
    /// Physical pixels of that monitor.
    pixels: (u32, u32),
    events: UnboundedSender<BodyEvent>,
}

impl Body {
    /// Connects to the desktop. Fails with a sentence the user can act on.
    pub async fn start(events: UnboundedSender<BodyEvent>) -> Result<Self, String> {
        let plugin = Plugin::locate()?;
        if !plugin.is_loaded() {
            return Err("The Hyprland plugin is not loaded or does not fit this Hyprland. Set it up in the settings, or run ./install.sh.".into());
        }
        let monitors = plugin.monitors().await.unwrap_or_default();
        let monitor = monitors.iter().find(|m| m.focused).or(monitors.first()).ok_or("Hyprland reports no monitors.")?;
        // shortcut: the overlay keeps this origin, so its drawings are off after a monitor was moved, until a restart.
        let screen = (monitor.area(), monitor.scale);
        plugin.listen(events.clone())?;
        let capture = capture::start(events.clone())?;
        Ok(Body {
            plugin,
            capture,
            output: monitor.name.clone(),
            screen,
            held: Cell::new(0),
            alone: Cell::new(false),
            sent: RefCell::new(Vec::new()),
            awake: RefCell::new(None),
            pixels: (monitor.width as u32, monitor.height as u32),
            events,
        })
    }
    /// Scale of the monitor the agent works on (physical pixels per logical pixel) and its area.
    pub fn screen(&self) -> (Rect, f64) {
        self.screen
    }
    /// An error and not an empty list: what cannot be listed cannot be painted over either.
    pub async fn windows(&self) -> Result<Vec<Window>, Refused> {
        #[derive(serde::Deserialize)]
        struct Row {
            id: WindowId,
            app: String,
            title: String,
            x: f64,
            y: f64,
            w: f64,
            h: f64,
            visible: bool,
            mine: bool,
            user: bool,
            agent: bool,
        }
        let rows = self.plugin.ask("windows").await?;
        let rows: Vec<Row> = sonic_rs::from_str(&rows).map_err(|_| Refused::Unsupported)?;
        Ok(rows.into_iter()
            .map(|r| Window {
                id: r.id,
                app: r.app,
                title: r.title,
                rect: Rect { x: r.x, y: r.y, w: r.w, h: r.h },
                visible: r.visible,
                mine: r.mine,
                user: r.user,
                agent: r.agent,
            })
            .collect())
    }
    /// Takes a picture. The agent's own sprites are never in it.
    pub async fn look(&self, look: Look) -> Result<Frame, Refused> {
        let (source, area) = match look {
            Look::Screen => {
                // Asked each time: the monitor may have been moved, turned or scaled since the start.
                let monitors = self.plugin.monitors().await?;
                let monitor = monitors.iter().find(|m| m.name == self.output).ok_or(Refused::Gone)?;
                (capture::Source::Screen(self.output.clone()), monitor.area())
            }
            Look::Window(id) => {
                // A window on another desktop has not painted since it went there.
                if self.plugin.ask(&format!("wake {id}")).await? == "asleep" {
                    compio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
                let window = self.windows().await?.into_iter().find(|w| w.id == id).ok_or(Refused::Gone)?;
                (capture::Source::Window(id), window.rect)
            }
        };
        let (reply, answer) = oneshot::channel();
        self.capture.send(capture::Request { source, reply }).map_err(|_| Refused::Gone)?;
        let picture = answer.await.map_err(|_| Refused::Gone)??;
        Ok(Frame { look, area, w: picture.w, h: picture.h, rgba: picture.rgba })
    }
    /// Brings a window from a desktop that is not shown to the user's screen. `Refused::Moved` when it had to.
    pub async fn bring(&self, window: WindowId) -> Result<(), Refused> {
        self.plugin.ask(&format!("bring {window}")).await.map(drop)
    }
    /// Moves the agent's pointer. With `window`, the point is delivered to that window even if it is covered.
    pub async fn point(&self, window: Option<WindowId>, x: f64, y: f64) -> Result<(), Refused> {
        self.plugin.ask(&format!("point {} {x} {y}", window.unwrap_or(0))).await.map(drop)
    }
    /// Relative motion, for programs that capture the mouse.
    pub async fn nudge(&self, dx: f64, dy: f64) -> Result<(), Refused> {
        self.plugin.ask(&format!("nudge {dx} {dy}")).await.map(drop)
    }
    /// Pressing a button also gives the agent's keyboard to that window, as for a person.
    pub async fn button(&self, button: Button, down: bool) -> Result<(), Refused> {
        let code = match button {
            Button::Left => 0x110,
            Button::Right => 0x111,
            Button::Middle => 0x112,
            Button::Back => 0x113,
            Button::Forward => 0x114,
        };
        self.plugin.ask(&format!("button {code} {}", down as u8)).await.map(drop)
    }
    /// `key` is a DOM key name: "Enter", "ArrowUp", "Control", "a", "F5".
    /// With "Meta" held, keys are desktop shortcuts and not input for a window.
    pub async fn key(&self, key: &str, down: bool) -> Result<(), Refused> {
        let code = keys::code(key).ok_or(Refused::Unsupported)?;
        let held = self.held.get();
        let meta_held = held & keys::META != 0;
        if keys::modifier(code) != Some(keys::META) {
            self.alone.set(false);
        }
        if let Some(bit) = keys::modifier(code) {
            self.held.set(if down { held | bit } else { held & !bit });
            if bit == keys::META {
                if !down && self.alone.take() {
                    // Configurations write it with or without Meta as its own modifier.
                    // Only when nothing is bound to the first form: after a timeout the second would press twice.
                    return match self.plugin.ask(&format!("chord {} {code}", held)).await {
                        Err(Refused::Unsupported) => self.plugin.ask(&format!("chord {} {code}", held & !bit)).await,
                        answer => answer,
                    }.map(drop);
                }
                self.alone.set(down && held & !bit == 0);
                return Ok(());
            }
            if down && meta_held {
                return Ok(());
            }
            // A modifier that went to a window before Meta was pressed is let go there.
            if !down && !self.sent.borrow().contains(&code) {
                return Ok(());
            }
            if down {
                self.sent.borrow_mut().push(code);
            } else {
                self.sent.borrow_mut().retain(|c| *c != code);
            }
        } else if meta_held {
            return if down { self.plugin.ask(&format!("chord {held} {code}")).await.map(drop) } else { Ok(()) };
        }
        self.plugin.ask_again(&format!("key {code} {}", down as u8)).await.map(drop)
    }
    /// Gives the agent's keyboard to the window and field where the user's keyboard is. For dictation.
    pub async fn follow_user(&self) -> Result<(), Refused> {
        self.plugin.ask("follow").await.map(drop)
    }
    /// Types any text into the window that has the agent's keyboard.
    pub async fn text(&self, text: &str) -> Result<(), Refused> {
        // Pieces of 48 characters, one request each. Characters above U+FFFF are left out, Chrome cuts them into garbage.
        let chars: Vec<char> = text.chars().filter(|c| *c as u32 <= 0xFFFF).collect();
        for piece in chars.chunks(48) {
            let piece: String = piece.iter().collect();
            self.plugin.ask_again(&format!("text {}", base64(piece.as_bytes()))).await?;
        }
        Ok(())
    }
    /// Wheel notches, positive is right and down.
    pub async fn wheel(&self, dx: i32, dy: i32) -> Result<(), Refused> {
        self.plugin.ask(&format!("wheel {dx} {dy}")).await.map(drop)
    }
    /// Lets go of every key and button the agent holds. Must work after any error.
    pub async fn release(&self) {
        self.held.set(0);
        self.sent.borrow_mut().clear();
        let _ = self.plugin.ask("release").await;
    }
    /// The surface for the pen. Called once, after `start`.
    pub fn glass(&self) -> Result<Glass, String> {
        let (area, scale) = self.screen;
        glass::start(&self.output, self.pixels, scale, (area.x, area.y), self.events.clone())
    }
    /// DOM name of the key that is held to talk.
    pub fn talk_key(&self, key: &str) {
        if let Some(code) = keys::code(key) {
            let _ = self.plugin.raw(&format!("flamewake talkkey {code}"));
        }
    }
    /// Keeps the screen awake while the agent works.
    // shortcut: when the inhibitor cannot be made the screen may sleep, nobody is told.
    pub fn awake(&self, on: bool) {
        let mut awake = self.awake.borrow_mut();
        if !on || awake.is_none() {
            *awake = if on { Awake::start().ok() } else { None };
        }
    }
    /// Desktop shortcuts as text for the head, one per line. Empty when unknown.
    pub async fn shortcuts(&self) -> String {
        shortcuts::text(&self.plugin)
    }
}
