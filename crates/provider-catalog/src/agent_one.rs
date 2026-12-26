//! The agent-one model list: a Next.js page whose data ships as JSON inside script chunks.
//! The page is decoded and parsed as JSON objects and checked by a schema, never pattern-matched.

use std::path::Path;
use std::sync::Arc;

use fl_base::{BoxFuture, Result, json};
use fl_config::{ModelConfig, validate_model};
use fl_proto::model_name::format_model_name;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::source::{CatalogLoadOptions, CatalogSource, Memo, SourceSpec, load_source};
use crate::wanted::Wanted;

const AGENT_ONE_URL: &str = "https://models.agent-one.dev/list";
const FLIGHT: &str = "self.__next_f.push([1,";
const ID_OBJECT: &str = "{\"id\":\"";

pub(crate) static MEMO: Memo<IndexMap<String, ModelConfig>> = Memo::new();

static SPEC: SourceSpec<ModelConfig> = SourceSpec {
    source: CatalogSource::AgentOne,
    file: "agent-one.json",
    url: AGENT_ONE_URL,
    accept: "text/html",
    memo: &MEMO,
    parse: |page| Ok(parse_agent_one(page)),
    parse_cache: cached_models,
    cache: Some(|models| Ok(json::stringify(&serde_json::to_value(models)?))),
};

/// The models of agent-one, by id.
pub fn load_agent_one(
    cwd: &Path,
    options: CatalogLoadOptions,
) -> BoxFuture<'static, Arc<IndexMap<String, ModelConfig>>> {
    let cwd = cwd.to_owned();
    Box::pin(async move { load_source(&cwd, &SPEC, &options, None).await })
}

/// Those that can answer a lookup.
pub(crate) async fn load_agent_one_for(
    cwd: &Path,
    wanted: Arc<Wanted>,
) -> Arc<IndexMap<String, ModelConfig>> {
    load_source(cwd, &SPEC, &CatalogLoadOptions::default(), Some(wanted)).await
}

#[derive(Deserialize)]
struct Features {
    reasoning: Option<bool>,
    tool_call: Option<bool>,
    attachment: Option<bool>,
}

#[derive(Deserialize)]
struct Limit {
    context: Option<f64>,
    output: Option<f64>,
}

#[derive(Deserialize)]
struct RawModel {
    id: String,
    name: Option<String>,
    features: Option<Features>,
    limit: Option<Limit>,
}

/// Index of the quote that closes the JSON string opened at `start`.
fn string_end(text: &[u8], start: usize) -> Option<usize> {
    let mut index = start + 1;
    while index < text.len() {
        match text[index] {
            b'\\' => index += 1,
            b'"' => return Some(index),
            _ => {}
        }
        index += 1;
    }
    None
}

/// Index right after the brace that closes the object opened at `start`.
fn object_end(text: &[u8], start: usize) -> Option<usize> {
    let (mut depth, mut index) = (0usize, start);
    while index < text.len() {
        match text[index] {
            b'"' => index = string_end(text, index)?,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// The decoded script chunks joined in order; a plain JSON body passes through.
fn page_data(raw: &str) -> String {
    if !raw.contains(FLIGHT) {
        return raw.to_owned();
    }
    let mut parts = String::new();
    let mut from = 0;
    while let Some(at) = raw[from..].find(FLIGHT) {
        let start = from + at + FLIGHT.len();
        let quoted = raw.as_bytes().get(start) == Some(&b'"');
        let Some(end) = quoted.then(|| string_end(raw.as_bytes(), start)).flatten() else {
            from = start;
            continue;
        };
        if let Ok(part) = json::parse_as::<String>(&raw[start..=end]) {
            parts.push_str(&part);
        }
        from = end + 1;
    }
    parts
}

/// Top-level JSON objects that start with an id: providers with models, or bare models.
fn id_objects(text: &str) -> Vec<Value> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(ID_OBJECT) {
        let at = from + at;
        let Some(end) = object_end(text.as_bytes(), at) else {
            break;
        };
        match json::parse(&text[at..end]) {
            Ok(value) => {
                found.push(value);
                from = end;
            }
            Err(_) => from = at + ID_OBJECT.len(),
        }
    }
    found
}

fn raw_models(text: &str) -> Vec<RawModel> {
    let mut models = Vec::new();
    for mut value in id_objects(text) {
        let is_provider = value.get("id").is_some_and(Value::is_string)
            && value.get("models").is_some_and(Value::is_object);
        let candidates: Vec<Value> = match value.get_mut("models").map(Value::take) {
            Some(Value::Object(map)) if is_provider => {
                map.into_iter().map(|(_, value)| value).collect()
            }
            _ => vec![value],
        };
        models.extend(
            candidates
                .into_iter()
                .filter_map(|candidate| RawModel::deserialize(candidate).ok())
                .filter(|m| !m.id.is_empty() && (m.features.is_some() || m.limit.is_some())),
        );
    }
    models
}

/// One entry per id: a stated name, the largest limits and every capability any listing confirmed.
fn merge(previous: Option<&ModelConfig>, raw: &RawModel) -> Option<ModelConfig> {
    let limit = |before: Option<u64>, now: Option<f64>| {
        let value = (before.unwrap_or(0) as f64).max(now.unwrap_or(0.0));
        match value {
            v if v <= 0.0 => Some(None),
            v if v.fract() == 0.0 => Some(Some(v as u64)),
            _ => None,
        }
    };
    let flag = |before: Option<bool>, now: Option<bool>| match (before, now) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), _) | (_, Some(false)) => Some(false),
        _ => None,
    };
    let features = raw.features.as_ref();
    let context = limit(
        previous.and_then(|p| p.context),
        raw.limit.as_ref().and_then(|l| l.context),
    )?;
    let output = limit(
        previous.and_then(|p| p.output),
        raw.limit.as_ref().and_then(|l| l.output),
    )?;
    let stated = raw
        .name
        .clone()
        .filter(|name| !name.is_empty() && *name != raw.id);
    let sees = previous.and_then(|p| p.vision) == Some(true)
        || features.and_then(|f| f.attachment) == Some(true);
    let mut model = ModelConfig {
        name: stated
            .or_else(|| previous.and_then(|p| p.name.clone()))
            .or_else(|| Some(format_model_name(&raw.id))),
        context,
        output,
        reasoning: flag(
            previous.and_then(|p| p.reasoning),
            features.and_then(|f| f.reasoning),
        ),
        tools: flag(
            previous.and_then(|p| p.tools),
            features.and_then(|f| f.tool_call),
        ),
        vision: sees.then_some(true),
        source: Some("agent-one".to_owned()),
        ..Default::default()
    };
    validate_model(&mut model).ok()?;
    Some(model)
}

/// The models that an earlier read of the page cached. Its entries never name a canonical id.
fn cached_models(text: &str, wanted: Option<&Wanted>) -> Result<IndexMap<String, ModelConfig>> {
    let entries: IndexMap<String, &RawValue> = serde_json::from_str(text)?;
    let covered = |id: &str| wanted.is_none_or(|wanted| wanted.covers(id, None));
    let models = entries.into_iter().filter(|(id, _)| covered(id));
    let models = models.filter_map(|(id, value)| {
        let mut model: ModelConfig = serde_json::from_str(value.get()).ok()?;
        validate_model(&mut model).ok()?;
        Some((id, model))
    });
    Ok(models.collect())
}

/// The models that the page lists.
pub fn parse_agent_one(page: &str) -> IndexMap<String, ModelConfig> {
    let mut output = IndexMap::new();
    for model in raw_models(&page_data(page)) {
        if let Some(merged) = merge(output.get(&model.id), &model) {
            output.insert(model.id, merged);
        }
    }
    output
}
