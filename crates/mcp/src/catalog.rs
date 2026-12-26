//! Resources and prompts that a server offers.

use std::sync::{Mutex, MutexGuard, PoisonError};

use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::Client;
use crate::definition::filled;
use crate::problem::Failure;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResource {
    #[serde(deserialize_with = "filled")]
    pub uri: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotations: Option<JsonObject>,
    /// Holds the wishes of a widget page.
    #[serde(rename = "_meta", skip_serializing)]
    pub(crate) meta: Option<JsonObject>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceTemplate {
    #[serde(deserialize_with = "filled")]
    pub uri_template: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotations: Option<JsonObject>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpPromptArgument {
    #[serde(deserialize_with = "filled")]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpPrompt {
    #[serde(deserialize_with = "filled")]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<McpPromptArgument>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub(crate) enum McpResourceBody {
    Text {
        text: String,
    },
    /// The bytes in Base64.
    Blob {
        blob: String,
    },
}

/// One part of a resource.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct McpResourceContent {
    #[serde(deserialize_with = "filled")]
    pub uri: String,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(rename = "_meta", default)]
    pub meta: Option<JsonObject>,
    #[serde(flatten)]
    pub body: McpResourceBody,
}

impl McpResourceContent {
    /// The content for the model, where bytes are only named.
    pub fn to_text(&self) -> String {
        match &self.body {
            McpResourceBody::Text { text } => text.clone(),
            McpResourceBody::Blob { blob } => {
                let kind = self
                    .mime_type
                    .as_deref()
                    .unwrap_or("application/octet-stream");
                format!("[blob {kind}, {} bytes]", blob.len() * 3 / 4)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct McpPromptMessage {
    pub role: String,
    pub content: Value,
}

/// A prompt with its arguments filled in.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct McpPromptResult {
    #[serde(default)]
    pub description: Option<String>,
    pub messages: Vec<McpPromptMessage>,
}

fn read<T: DeserializeOwned>(method: &str, value: Value) -> Result<T> {
    fl_base::json::from_value(value).map_err(|error| {
        Failure::NotMcp.error(format!("MCP {method} returned invalid data: {error}"))
    })
}

/// The parts of a resource; there is at least one.
pub(crate) async fn read_resource(client: &Client, uri: &str) -> Result<Vec<McpResourceContent>> {
    if uri.trim().is_empty() {
        return Err(Error::invalid("MCP resource uri is required"));
    }
    let mut result = client.read_resource(uri).await?;
    let contents = result.remove("contents").unwrap_or_default();
    let contents: Vec<McpResourceContent> = read("resources/read", contents)?;
    if contents.is_empty() {
        return Err(Failure::NotMcp.error("MCP resources/read returned invalid data: no contents"));
    }
    Ok(contents)
}

pub(crate) async fn get_prompt(
    client: &Client,
    name: &str,
    arguments: JsonObject,
) -> Result<McpPromptResult> {
    if name.trim().is_empty() {
        return Err(Error::invalid("MCP prompt name is required"));
    }
    if arguments
        .iter()
        .any(|(key, value)| key.is_empty() || !value.is_string())
    {
        return Err(Error::invalid(
            "MCP prompt arguments must be a record of strings",
        ));
    }
    let arguments = Some(arguments).filter(|arguments| !arguments.is_empty());
    read(
        "prompts/get",
        client.get_prompt(name, arguments).await?.into(),
    )
}

/// A list of the server: what it was last, and whether it has to be loaded again.
struct Cached<T> {
    items: Vec<T>,
    fresh: bool,
    generation: u64,
}

impl<T> Default for Cached<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            fresh: false,
            generation: 0,
        }
    }
}

struct List<T>(Mutex<Cached<T>>);

impl<T> Default for List<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Clone> List<T> {
    fn lock(&self) -> MutexGuard<'_, Cached<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn items(&self) -> Vec<T> {
        self.lock().items.clone()
    }

    fn invalidate(&self) {
        let mut list = self.lock();
        list.fresh = false;
        list.generation += 1;
    }

    /// A list that cannot be loaded keeps what it had.
    async fn load(&self, load: impl Future<Output = Result<Vec<T>>>) {
        let generation = {
            let list = self.lock();
            if list.fresh {
                return;
            }
            list.generation
        };
        let Ok(items) = load.await else { return };
        let mut list = self.lock();
        list.items = items;
        list.fresh = list.generation == generation;
    }
}

/// The catalogs of one connection. A list is loaded once until the server says that it changed.
#[derive(Default)]
pub(crate) struct Catalogs {
    resources: List<McpResource>,
    templates: List<McpResourceTemplate>,
    prompts: List<McpPrompt>,
}

/// The lists of a server at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct McpServerCatalogs {
    pub server: String,
    pub resources: Vec<McpResource>,
    pub resource_templates: Vec<McpResourceTemplate>,
    pub prompts: Vec<McpPrompt>,
}

impl Catalogs {
    pub async fn load(&self, client: &Client) {
        let resources = async {
            if client.has_resources() {
                self.resources.load(client.list_resources()).await;
            }
        };
        let templates = async {
            if client.has_resources() {
                self.templates.load(client.list_templates()).await;
            }
        };
        let prompts = async {
            if client.has_prompts() {
                self.prompts.load(client.list_prompts()).await;
            }
        };
        tokio::join!(resources, templates, prompts);
    }

    pub fn invalidate_resources(&self) {
        self.resources.invalidate();
        self.templates.invalidate();
    }

    pub fn invalidate_prompts(&self) {
        self.prompts.invalidate();
    }

    pub fn now(&self, server: &str) -> McpServerCatalogs {
        McpServerCatalogs {
            server: server.to_owned(),
            resources: self.resources.items(),
            resource_templates: self.templates.items(),
            prompts: self.prompts.items(),
        }
    }
}
