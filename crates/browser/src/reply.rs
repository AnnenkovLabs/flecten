//! What the helper says about its pages, and what the window hears of them.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Error, Result};
use fl_proto_services::browser_extensions::BrowserMode;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// Who opened a browser or acts in it.
pub type OpenedBy = fl_proto_services::browser::VisitBy;

/// The outcome of a browser tool. `text` is what the page says; `notes` are lines of Flecten itself.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct BrowserReply {
    pub ok: bool,
    pub text: String,
    pub url: String,
    #[serde(default)]
    pub notes: Vec<String>,
    /// Why it failed, in one line of Flecten.
    #[serde(default)]
    pub error: Option<String>,
    /// `act` only: how each request to the person ended, as the window shows it.
    #[serde(default)]
    pub handoffs: Option<Vec<Value>>,
    /// `act` only: the person took control after this many steps.
    #[serde(default)]
    pub taken: Option<u64>,
    /// `read` only: the page and its frames as Markdown.
    #[serde(default)]
    pub texts: Option<Vec<FrameText>>,
    #[serde(default)]
    pub images: Vec<Picture>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FrameText {
    pub url: String,
    pub text: String,
    /// The main part alone.
    pub partial: bool,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    pub mime_type: String,
    #[serde(rename = "data", deserialize_with = "from_base64")]
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} of {} bytes", self.mime_type, self.bytes.len())
    }
}

/// What a devtools tool found out: words, or the body of a response.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DevtoolsReply {
    /// Address of the page.
    pub url: String,
    #[serde(default)]
    pub text: String,
    #[serde(default, deserialize_with = "some_from_base64")]
    pub body: Option<Vec<u8>>,
}

fn from_base64<'de, D: Deserializer<'de>>(input: D) -> std::result::Result<Vec<u8>, D::Error> {
    let text = String::deserialize(input)?;
    STANDARD.decode(text).map_err(serde::de::Error::custom)
}

fn some_from_base64<'de, D: Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Vec<u8>>, D::Error> {
    from_base64(input).map(Some)
}

pub(crate) fn decode_base64(text: &str) -> Result<Vec<u8>> {
    let decoded = STANDARD.decode(text);
    decoded.map_err(|error| Error::invalid(format!("The picture is broken: {error}")))
}

/// An event for the window, as `BrowserEvent` in `shared/browser.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BrowserEvent {
    State {
        #[serde(serialize_with = "shared")]
        state: Arc<Value>,
    },
    /// A JPEG picture of the active page in base64, only while someone watches.
    Frame {
        session_id: String,
        page_id: u64,
        data: String,
    },
}

fn shared<S: Serializer>(value: &Arc<Value>, output: S) -> std::result::Result<S::Ok, S::Error> {
    value.as_ref().serialize(output)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Installing,
    Starting,
    Open,
    Closed,
    Failed,
}

/// Who acts on the page. `Paused`: nobody, while the person draws on a still picture of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Control {
    Agent,
    Person,
    Paused,
}

/// The part of a browser's state that the core decides on.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserView {
    pub status: Status,
    pub mode: BrowserMode,
    pub control: Control,
    /// Address of the active tab.
    pub url: Option<String>,
    /// Whether the agent is at a step or waits for the person.
    pub(crate) busy: bool,
}

#[derive(Deserialize)]
struct Page {
    url: String,
    active: bool,
}

#[derive(Deserialize)]
struct Shown {
    status: Status,
    mode: BrowserMode,
    control: Control,
    pages: Vec<Page>,
    #[serde(default)]
    step: Value,
    #[serde(default)]
    handoff: Value,
}

impl BrowserView {
    pub(crate) fn read(state: &Value) -> Result<Self> {
        let shown = Shown::deserialize(state)
            .map_err(|error| Error::invalid(format!("Browser state: {error}")))?;
        let active = shown.pages.into_iter().find(|page| page.active);
        Ok(Self {
            status: shown.status,
            mode: shown.mode,
            control: shown.control,
            url: active.map(|page| page.url),
            busy: !shown.step.is_null() || !shown.handoff.is_null(),
        })
    }
}
