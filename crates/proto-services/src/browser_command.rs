//! What the browser pane asks of the runtime.

use fl_proto::check::{count, len, opt_len, range, strings};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use crate::browser::LoginKind;
use crate::browser_extensions::BrowserMode;

const URL: usize = 8_192;
const SITES: usize = 20_000;

str_enum!(PaneMove {
    Url = "url", Back = "back", Forward = "forward", Reload = "reload", Stop = "stop",
});
str_enum!(TabOperation { New = "new", Select = "select", Close = "close" });
str_enum!(ControlHolder { Agent = "agent", Person = "person" });
str_enum!(SaveChoice { Save = "save", Skip = "skip", Never = "never" });
str_enum!(LogSource { Console = "console", Network = "network" });
str_enum!(PointerButton { Left = "left", Right = "right", Middle = "middle" });
str_enum!(MarkKind { Pen = "pen", Arrow = "arrow", Box = "box", Text = "text" });
str_enum!(MarkColour { Red = "red", Blue = "blue", Green = "green" });
str_enum!(ChoiceEnd { Send = "send", Cancel = "cancel" });

/// A piece of a file that the person chose for a file field of the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePiece {
    /// Which file of the choice this continues or starts.
    pub file: u32,
    pub name: String,
    pub mime_type: String,
    /// In base64.
    pub data: String,
}

impl Validate for FilePiece {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.name, 1, 255, path, "name")?;
        len(&self.mime_type, 0, 200, path, "mimeType")?;
        len(&self.data, 0, 3_000_000, path, "data")
    }
}

/// Positions are CSS pixels of the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BrowserInput {
    Move {
        x: f64,
        y: f64,
    },
    Down {
        x: f64,
        y: f64,
        button: PointerButton,
        clicks: u8,
    },
    Up {
        x: f64,
        y: f64,
        button: PointerButton,
        clicks: u8,
    },
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    /// Key names with their modifiers, as in `Control+a`.
    Key {
        key: String,
    },
    Text {
        text: String,
    },
    /// The reply holds the selected text for the clipboard of the window.
    Copy,
    Cut,
}

fn position(x: f64, y: f64, path: &str) -> Result<(), Issue> {
    range(x, -10_000.0, 10_000.0, path, "x")?;
    range(y, -10_000.0, 10_000.0, path, "y")
}

impl Validate for BrowserInput {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            Self::Move { x, y } | Self::Wheel { x, y, .. } => position(*x, *y, path),
            Self::Down { x, y, clicks, .. } | Self::Up { x, y, clicks, .. } => {
                position(*x, *y, path)?;
                range((*clicks).into(), 1.0, 3.0, path, "clicks")
            }
            Self::Key { key } => len(key, 1, 64, path, "key"),
            Self::Text { text } => len(text, 1, 100_000, path, "text"),
            Self::Copy | Self::Cut => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MarkPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserMark {
    pub kind: MarkKind,
    pub colour: MarkColour,
    /// pen: the line. arrow: tail and tip. box: two corners. text: its top left corner.
    pub points: Vec<MarkPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Validate for BrowserMark {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.points.len(), 1, 2_000, path, "points")?;
        opt_len(&self.text, 0, 2_000, path, "text")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserDrawing {
    /// The page with the marks on it, as a JPEG in base64.
    pub picture: String,
    pub marks: Vec<BrowserMark>,
    /// What the person wants changed, in their words.
    pub text: String,
}

impl Validate for BrowserDrawing {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.picture, 0, 4_000_000, path, "picture")?;
        count(self.marks.len(), 0, 200, path, "marks")?;
        self.marks.validate(&fl_proto::check::join(path, "marks"))?;
        len(&self.text, 0, 20_000, path, "text")
    }
}

/// What the person does with the page of an open browser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum PageCommand {
    /// Repeated while the pane is visible; the page takes its shape.
    Watch {
        width: u32,
        height: u32,
    },
    Unwatch,
    Navigate {
        to: PaneMove,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    Tab {
        operation: TabOperation,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u32>,
    },
    Input {
        input: BrowserInput,
    },
    /// The choice for the waiting file field, piece by piece, then its end.
    Files {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        piece: Option<FilePiece>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<ChoiceEnd>,
    },
    Control {
        holder: ControlHolder,
    },
    /// The person cannot do what a handoff asks.
    Decline {
        id: String,
    },
    Pause,
    Resume {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        drawing: Option<BrowserDrawing>,
    },
    /// Without a login the request of the page is refused.
    Passkey {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        login: Option<String>,
    },
    SaveLogin {
        id: String,
        choice: SaveChoice,
    },
    Logs {
        source: LogSource,
        after: u64,
    },
}

impl Validate for PageCommand {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            Self::Watch { width, height } => {
                range((*width).into(), 64.0, 4_096.0, path, "width")?;
                range((*height).into(), 64.0, 4_096.0, path, "height")
            }
            Self::Navigate { url, .. } => opt_len(url, 0, URL, path, "url"),
            Self::Tab { id: Some(id), .. } => {
                range((*id).into(), 1.0, f64::from(u32::MAX), path, "id")
            }
            Self::Input { input } => input.validate("input"),
            Self::Files { piece, .. } => piece.validate("piece"),
            Self::Resume { drawing } => drawing.validate("drawing"),
            _ => Ok(()),
        }
    }
}

/// What the pane asks for beside the page itself.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "action", rename_all_fields = "camelCase")]
pub enum BrowserCommand {
    #[serde(rename = "state")]
    State { session_id: String },
    #[serde(rename = "open")]
    Open {
        session_id: String,
        mode: BrowserMode,
        url: Option<String>,
        /// Absent keeps the profile that this project used last.
        profile: Option<String>,
        /// False starts a clean browser, to see whether an extension causes a problem.
        extensions: Option<bool>,
    },
    #[serde(rename = "close")]
    Close { session_id: String },
    #[serde(rename = "logins.sources")]
    Sources {},
    #[serde(rename = "logins.sites")]
    Sites { source: String },
    #[serde(rename = "logins.import")]
    Import {
        source: String,
        sites: Vec<String>,
        kinds: Vec<LoginKind>,
        profile: Option<String>,
    },
    /// Passwords from the CSV file that every browser can export.
    #[serde(rename = "logins.importFile")]
    ImportFile { text: String },
    #[serde(rename = "logins.list")]
    List {},
    #[serde(rename = "logins.remove")]
    Remove { sites: Vec<String> },
    /// The person answered the first offer to import, so it is not shown again.
    #[serde(rename = "logins.offered")]
    Offered {},
}

fn session(id: &str, path: &str) -> Result<(), Issue> {
    len(id, 1, 200, path, "sessionId")
}

impl Validate for BrowserCommand {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            Self::State { session_id } | Self::Close { session_id } => session(session_id, path),
            Self::Open {
                session_id,
                url,
                profile,
                ..
            } => {
                session(session_id, path)?;
                opt_len(url, 0, URL, path, "url")?;
                opt_len(profile, 0, 200, path, "profile")
            }
            Self::Import {
                sites,
                kinds,
                profile,
                ..
            } => {
                strings(sites, SITES, 1, 253, path, "sites")?;
                count(kinds.len(), 1, usize::MAX, path, "kinds")?;
                opt_len(profile, 0, 200, path, "profile")
            }
            Self::ImportFile { text } => len(text, 0, 3_500_000, path, "text"),
            Self::Remove { sites } => {
                count(sites.len(), 1, SITES, path, "sites")?;
                strings(sites, SITES, 1, 253, path, "sites")
            }
            Self::Sources {} | Self::Sites { .. } | Self::List {} | Self::Offered {} => Ok(()),
        }
    }
}

parsed!(BrowserCommand, PageCommand);
