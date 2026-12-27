//! What a server on this machine says about its models beyond the OpenAI list.

use std::sync::Arc;
use std::time::Duration;

use fl_base::Abort;
use fl_base::strings::is_digits;
use fl_config::ModelConfig;
use fl_provider_wire::{
    HeaderMap, HeaderValue, HttpErrors, ProviderFetch, ProviderFetchOptions, create_provider_fetch,
};
use futures_util::future::{join_all, join3};
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::fetch::{Reply, get_json};

const TIMEOUT: Duration = Duration::from_secs(4);

pub(crate) struct LocalModel {
    id: String,
    /// The longest window the model supports.
    context: Option<u64>,
    /// The window the server runs it with; a longer prompt is cut without a word.
    window: Option<u64>,
    tools: bool,
    vision: bool,
    reasoning: bool,
    source: &'static str,
}

#[derive(Default)]
pub(crate) struct LocalDiscovery {
    pub models: Vec<LocalModel>,
    pub sources: Vec<&'static str>,
}

fn numeric(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number
            .as_f64()
            .filter(|v| *v > 0.0 && v.fract() == 0.0)
            .map(|v| v as u64),
        Value::String(text) if is_digits(text) => text.parse().ok(),
        _ => None,
    }
    .filter(|number| *number > 0)
}

fn has(model: &Value, capability: &str) -> bool {
    let list = model.get("capabilities").and_then(Value::as_array);
    list.into_iter().flatten().any(|v| v == capability)
}

/// The `num_ctx` line of a Modelfile, as `/api/show` lists it in `parameters`.
fn num_ctx(show: &Value) -> Option<u64> {
    let lines = show.get("parameters")?.as_str()?.lines();
    lines
        .map(str::split_whitespace)
        .find_map(|mut words| match (words.next()?, words.next()?) {
            ("num_ctx", value) => value.parse().ok(),
            _ => None,
        })
}

fn text<'a>(model: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| model.get(key)?.as_str())
}

struct Server<'a> {
    fetch: Arc<dyn ProviderFetch>,
    origin: String,
    headers: &'a HeaderMap,
    signal: &'a Abort,
}

impl Server<'_> {
    async fn ask(&self, path: &str, body: Option<String>) -> Option<Value> {
        let url = format!("{}{path}", self.origin);
        let mut headers = self.headers.clone();
        if body.is_some() {
            let json = HeaderValue::from_static("application/json");
            headers.entry("content-type").or_insert(json);
        }
        let reply = get_json(
            self.fetch.as_ref(),
            &url,
            &headers,
            body,
            TIMEOUT,
            self.signal,
        );
        match reply.await {
            Reply::Json(value) => Some(value),
            _ => None,
        }
    }

    async fn ollama(&self) -> Vec<LocalModel> {
        let tags = self.ask("/api/tags", None).await;
        let models = tags
            .as_ref()
            .and_then(|tags| tags.get("models")?.as_array());
        if models.is_none_or(Vec::is_empty) {
            return Vec::new();
        }
        // The models in memory, with the window they were loaded with.
        let running = self.ask("/api/ps", None).await.unwrap_or_default();
        let running = running.get("models").and_then(Value::as_array);
        let loaded = |name: &str| {
            let models = running.into_iter().flatten();
            let mut named = models.filter(|model| text(model, &["name", "model"]) == Some(name));
            named.find_map(|model| numeric(model.get("context_length")))
        };
        let loaded = &loaded;
        let asked = models
            .into_iter()
            .flatten()
            .take(16)
            .map(|entry| async move {
                let name = text(entry, &["name", "model"])?;
                let body = json!({ "name": name }).to_string();
                let show = self.ask("/api/show", Some(body)).await.unwrap_or_default();
                let context = show
                    .get("model_info")
                    .and_then(Value::as_object)
                    .and_then(|info| {
                        info.iter()
                            .filter(|(key, _)| key.ends_with(".context_length"))
                            .find_map(|(_, value)| numeric(Some(value)))
                    });
                Some(LocalModel {
                    id: name.to_owned(),
                    context,
                    window: loaded(name).or_else(|| num_ctx(&show)),
                    tools: has(&show, "tools"),
                    vision: has(&show, "vision"),
                    reasoning: has(&show, "thinking"),
                    source: "ollama",
                })
            });
        join_all(asked).await.into_iter().flatten().collect()
    }

    async fn lm_studio(&self) -> Vec<LocalModel> {
        for path in ["/api/v1/models", "/v1/models"] {
            let body = self.ask(path, None).await.unwrap_or_default();
            let list = ["models", "data"]
                .iter()
                .find_map(|key| body.get(key)?.as_array());
            let found: Vec<LocalModel> = list
                .into_iter()
                .flatten()
                .filter_map(|model| {
                    let context = ["max_context_length", "context_length", "maxContextLength"]
                        .iter()
                        .find_map(|key| model.get(key).filter(|v| !v.is_null()));
                    let loaded = model.pointer("/loaded_instances/0/config/context_length");
                    Some(LocalModel {
                        id: text(model, &["id", "modelKey", "key"])?.to_owned(),
                        context: numeric(context),
                        window: numeric(loaded.or_else(|| model.get("loaded_context_length"))),
                        tools: has(model, "tool_use") || has(model, "tools"),
                        vision: has(model, "vision"),
                        reasoning: false,
                        source: "lmstudio",
                    })
                })
                .collect();
            if !found.is_empty() {
                return found;
            }
        }
        Vec::new()
    }

    async fn llama_cpp(&self) -> Vec<LocalModel> {
        let props = self.ask("/props", None).await.unwrap_or_default();
        let settings = props.get("default_generation_settings");
        let context = settings
            .and_then(|s| s.get("n_ctx"))
            .filter(|v| !v.is_null())
            .or_else(|| props.get("n_ctx"));
        let Some(context) = numeric(context) else {
            return Vec::new();
        };
        let body = self.ask("/v1/models", None).await.unwrap_or_default();
        let data = body.get("data").and_then(Value::as_array);
        data.into_iter()
            .flatten()
            .filter_map(|entry| entry.get("id")?.as_str().filter(|id| !id.is_empty()))
            .map(|id| LocalModel {
                id: id.to_owned(),
                context: Some(context),
                window: Some(context),
                tools: false,
                vision: false,
                reasoning: false,
                source: "llamacpp",
            })
            .collect()
    }
}

fn local_origin(base_url: &str) -> Option<String> {
    let url = url::Url::parse(base_url).ok()?;
    matches!(url.host_str()?, "localhost" | "127.0.0.1" | "::1" | "[::1]")
        .then(|| url.origin().ascii_serialization())
}

/// Asks Ollama, LM Studio and llama.cpp; only a loopback address is asked.
pub(crate) async fn discover_local(
    base_url: &str,
    headers: &HeaderMap,
    signal: &Abort,
) -> LocalDiscovery {
    let Some(origin) = local_origin(base_url) else {
        return LocalDiscovery::default();
    };
    let options = ProviderFetchOptions {
        http_errors: HttpErrors::Answer,
        ..Default::default()
    };
    let Ok(fetch) = create_provider_fetch(options) else {
        return LocalDiscovery::default();
    };
    let server = Server {
        fetch,
        origin,
        headers,
        signal,
    };
    let (ollama, studio, llama) =
        join3(server.ollama(), server.lm_studio(), server.llama_cpp()).await;
    let mut found = LocalDiscovery::default();
    for models in [ollama, studio, llama] {
        found
            .sources
            .extend(models.first().map(|model| model.source));
        found.models.extend(models);
    }
    found
}

/// Fills what the API list did not say; what it denied stays denied.
pub(crate) fn merge_local(models: &mut IndexMap<String, ModelConfig>, local: &[LocalModel]) {
    for entry in local {
        let index = models.get_index_of(&entry.id).or_else(|| {
            models.keys().position(|id| {
                id.ends_with(&format!("/{}", entry.id)) || entry.id.ends_with(&format!("/{id}"))
            })
        });
        let Some((_, target)) = index.and_then(|at| models.get_index_mut(at)) else {
            continue;
        };
        // The window the server really runs wins over what the model could do.
        target.context = entry.window.or(target.context).or(entry.context);
        let fill = |current: Option<bool>, says: bool| current.or(says.then_some(true));
        target.tools = fill(target.tools, entry.tools);
        target.vision = fill(target.vision, entry.vision);
        target.reasoning = fill(target.reasoning, entry.reasoning);
        target.source = Some(entry.source.to_owned());
    }
}
