//! The body: everything that touches the operating system. One file per OS, the same API in each.
//! Nothing outside this folder may know which OS it runs on.


#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Body, Mic, fix, needs};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{Body, Mic, fix, needs};
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::{Body, Mic, fix, needs};

/// Logical desktop pixels, shared by all monitors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub type WindowId = u64;

#[derive(Clone, Debug)]
pub struct Window {
    pub id: WindowId,
    pub app: String,
    pub title: String,
    pub rect: Rect,
    /// On a workspace that is shown right now.
    pub visible: bool,
    /// Opened by the agent.
    pub mine: bool,
    /// The user's keyboard is here.
    pub user: bool,
    /// The agent's keyboard is here.
    pub agent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The monitor the agent works on.
    Screen,
    /// One window, even when it is covered or on a hidden workspace.
    Window(WindowId),
}

/// Pixels are RGBA, 4 bytes each, no padding between rows.
#[derive(Clone)]
pub struct Frame {
    pub look: Look,
    /// What part of the desktop the pixels cover.
    pub area: Rect,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

/// Why the body did not deliver input. The text goes to the head, so it says what to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The user is typing or moving the mouse in the same program.
    UserBusy,
    /// The window is not where the picture had it: just brought to the user's screen, moved, or another one is over it.
    Moved,
    /// A call before this one in the same answer was refused.
    Earlier,
    /// The thing to click on is nowhere in the picture.
    Missing,
    /// The target window is gone.
    Gone,
    /// The screen is locked or a system password prompt is open.
    Locked,
    /// This OS or program cannot take this input.
    Unsupported,
    /// The desktop did not answer in time: whether it took the request is not known.
    #[cfg_attr(windows, allow(dead_code))]
    NoAnswer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyEvent {
    /// Double Escape: stop everything.
    Stop,
    /// Talk key: true while the microphone must be on.
    Talk(bool),
    Locked(bool),
    /// The compositor, plugin or capture is gone for good.
    Lost,
}

/// A transparent surface over the whole monitor: above all windows, never takes clicks or focus, never in our pictures.
/// The pen draws on it with the GPU. Created hidden.
#[derive(Clone)]
pub struct Glass {
    pub pane: std::sync::Arc<dyn Pane>,
    /// Physical pixels.
    pub w: u32,
    pub h: u32,
    /// Physical pixels per logical pixel.
    pub scale: f64,
    /// Desktop position of the upper left corner, logical.
    pub x: f64,
    pub y: f64,
}

pub trait Pane: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle + Send + Sync {
    /// Hidden costs nothing. Shown again within one frame, transparent until the next picture is presented.
    fn show(&self, on: bool);
}
