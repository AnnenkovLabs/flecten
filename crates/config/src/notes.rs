//! The curated notes on models (`prompts/models.yaml`) and the connected models they describe.

use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Error, Result, prompt};
use fl_proto::model_identity::{base_identity, model_identity, model_leaf, version_order_key};
use fl_proto::model_variants::split_effort;
use serde::Deserialize;

use crate::schema::{HarnessConfig, ModelConfig};

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelNote {
    pub name: String,
    pub models: Vec<String>,
    pub good: Vec<String>,
    pub weak: Vec<String>,
    pub brief: String,
    pub check: String,
}

/// An enabled model of a connected provider.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelAddress {
    pub provider: String,
    pub model: String,
    pub definition: ModelConfig,
}

/// The text of the file and what it says.
type ReadNotes = (Cow<'static, str>, Arc<Vec<ModelNote>>);

/// Every curated note, in file order.
pub fn model_notes() -> Result<Arc<Vec<ModelNote>>> {
    // Every chat asks, and reading the file takes milliseconds. A dev build may see it change.
    static READ: Mutex<Option<ReadNotes>> = Mutex::new(None);
    let text = prompt!("models.yaml");
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, notes)) = read.as_ref().filter(|(known, _)| *known == text) {
        return Ok(notes.clone());
    }
    let notes = Arc::new(parse_notes(&text)?);
    *read = Some((text, notes.clone()));
    Ok(notes)
}

fn parse_notes(text: &str) -> Result<Vec<ModelNote>> {
    let mut notes: Vec<ModelNote> = serde_norway::from_str(text)
        .map_err(|e| Error::invalid(format!("invalid prompts/models.yaml: {e}")))?;
    for note in &mut notes {
        let lists = [&mut note.models, &mut note.good, &mut note.weak]
            .into_iter()
            .flatten();
        for text in lists.chain([&mut note.name, &mut note.brief, &mut note.check]) {
            *text = fl_base::strings::trim(text).to_owned();
        }
    }
    Ok(notes)
}

/// Whether one of `ids` is another spelling of `target`: separators, namespace, version order.
fn names(ids: &[String], target: &str) -> bool {
    let (identity, base) = (model_identity(target), base_identity(target));
    let direct = |id: &String| {
        model_identity(id) == identity || (!base.is_empty() && base_identity(id) == base)
    };
    if ids.iter().any(direct) {
        return true;
    }
    let Some(key) = version_order_key(&model_leaf(&identity)) else {
        return false;
    };
    ids.iter()
        .any(|id| version_order_key(&model_leaf(id)).as_ref() == Some(&key))
}

/// The note of a model among `notes`; `model` is its configuration, which may name it better.
pub fn find_note<'a>(
    notes: &'a [ModelNote],
    id: &str,
    model: Option<&ModelConfig>,
) -> Option<&'a ModelNote> {
    let target = model.and_then(|m| m.canonical_id.as_deref()).unwrap_or(id);
    let of = |target: &str| notes.iter().find(|note| names(&note.models, target));
    of(target).or_else(|| of(&split_effort(target)?.base))
}

/// The curated note of a configured model.
pub fn note_for(id: &str, model: Option<&ModelConfig>) -> Option<ModelNote> {
    find_note(&model_notes().ok()?, id, model).cloned()
}

/// Enabled tool-calling models of providers that need no key or have one; the current first.
pub fn connected_models(config: &HarnessConfig) -> Vec<ModelAddress> {
    let mut providers: Vec<_> = config.providers.iter().collect();
    providers.sort_by_key(|(id, _)| **id != config.provider);
    let mut models = Vec::new();
    for (provider, definition) in providers {
        let keyed = definition.api_key_env.as_deref().is_none_or(|variable| {
            definition.api_key.is_some()
                || definition.auth.is_some()
                || fl_base::env::text(variable).is_some()
        });
        if !keyed && *provider != config.provider {
            continue;
        }
        for (model, value) in &definition.models {
            if value.disabled != Some(true) && value.tools != Some(false) {
                models.push(ModelAddress {
                    provider: provider.clone(),
                    model: model.clone(),
                    definition: value.clone(),
                });
            }
        }
    }
    models
}

fn list(items: &[String]) -> String {
    items
        .iter()
        .map(|item| format!("- {item}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The end of a tool description. Deterministic, so the prompt cache holds.
pub fn model_notes_text(config: &HarnessConfig) -> String {
    let notes = model_notes().unwrap_or_default();
    let models = connected_models(config);
    let matched: Vec<_> = models
        .iter()
        .filter_map(|m| Some((find_note(&notes, &m.model, Some(&m.definition))?, m)))
        .collect();
    let mut sections = vec!["Model notes:".to_owned()];
    for note in notes.iter() {
        let addresses: Vec<String> = matched
            .iter()
            .filter(|(of, _)| std::ptr::eq(*of, note))
            .map(|(_, m)| format!("{}/{}", m.provider, m.model))
            .collect();
        if addresses.is_empty() {
            continue;
        }
        let more = match addresses.len().saturating_sub(4) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        sections.push(format!(
            "## {}\nAddresses: {}{more}\nGood at:\n{}\nWeak at:\n{}\nBrief: {}\nCheck: {}",
            note.name,
            addresses[..addresses.len().min(4)].join(", "),
            list(&note.good),
            list(&note.weak),
            note.brief,
            note.check,
        ));
    }
    let (provider, model) = (&config.provider, &config.model);
    sections.push(format!(
        "Your own work in this chat runs on {provider}/{model}."
    ));
    sections.join("\n\n")
}
