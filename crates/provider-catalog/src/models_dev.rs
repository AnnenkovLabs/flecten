//! The shape of the models.dev file, and the providers read from it.

use fl_base::Error;
use fl_base::json::{self, Issue, JsonObject};
use fl_config::{ModelConfig, Protocol, ProtocolBaseUrls};
use indexmap::IndexMap;
use serde::de::{DeserializeSeed, Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::mapping::provider_from_raw;
use crate::source::{CatalogSource, catalog_error};
use crate::wanted::Wanted;

/// A provider as a catalog describes it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogProvider {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_base_urls: Option<ProtocolBaseUrls>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    pub models: IndexMap<String, ModelConfig>,
    /// "models.dev", "agent-one" or "builtin".
    pub source: String,
}

/// A number that is never below zero.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(try_from = "f64")]
pub(crate) struct Amount(pub f64);

impl TryFrom<f64> for Amount {
    type Error = &'static str;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        (value >= 0.0)
            .then_some(Self(value))
            .ok_or("Too small: expected number to be >=0")
    }
}

/// The smallest reasoning budget; -1 stands for automatic.
fn budget_minimum<'de, D: Deserializer<'de>>(input: D) -> Result<Option<f64>, D::Error> {
    let value = f64::deserialize(input)?;
    if value == -1.0 || value >= 0.0 {
        Ok(Some(value))
    } else {
        Err(D::Error::custom("Invalid input"))
    }
}

#[derive(Deserialize)]
pub(crate) struct RawCost {
    pub input: Option<Amount>,
    pub output: Option<Amount>,
    pub cache_read: Option<Amount>,
    pub cache_write: Option<Amount>,
    pub tiers: Option<Vec<RawTier>>,
}

/// The prices past a threshold, such as `{"type": "context", "size": 200000}`.
#[derive(Deserialize)]
pub(crate) struct RawTier {
    #[serde(flatten)]
    pub cost: RawCost,
    pub tier: Option<RawThreshold>,
}

#[derive(Deserialize)]
pub(crate) struct RawThreshold {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub size: Option<u64>,
}

#[derive(Deserialize)]
pub(crate) struct RawReasoningOption {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub values: Option<Vec<String>>,
    #[serde(default, deserialize_with = "budget_minimum", rename = "min")]
    _min: Option<f64>,
    #[serde(rename = "max")]
    _max: Option<Amount>,
}

#[derive(Deserialize)]
pub(crate) struct RawModalities {
    pub input: Option<Vec<String>>,
    pub output: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub(crate) struct RawLimit {
    pub context: Option<Amount>,
    pub output: Option<Amount>,
    pub input: Option<Amount>,
}

#[derive(Deserialize)]
pub(crate) struct RawEndpoint {
    pub npm: Option<String>,
    pub api: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct RawRequest {
    pub body: Option<JsonObject>,
    pub headers: Option<IndexMap<String, String>>,
}

#[derive(Deserialize)]
pub(crate) struct RawMode {
    pub cost: Option<RawCost>,
    pub provider: Option<RawRequest>,
}

#[derive(Deserialize)]
pub(crate) struct RawExperimental {
    pub modes: Option<IndexMap<String, RawMode>>,
}

#[derive(Deserialize)]
pub(crate) struct RawModel {
    pub id: Option<String>,
    pub name: Option<String>,
    pub reasoning: Option<bool>,
    pub reasoning_options: Option<Vec<RawReasoningOption>>,
    pub tool_call: Option<bool>,
    pub structured_output: Option<bool>,
    pub temperature: Option<bool>,
    pub attachment: Option<bool>,
    pub modalities: Option<RawModalities>,
    pub limit: Option<RawLimit>,
    pub canonical_model_id: Option<String>,
    pub provider: Option<RawEndpoint>,
    pub cost: Option<RawCost>,
    pub knowledge: Option<String>,
    pub release_date: Option<String>,
    pub open_weights: Option<bool>,
    pub experimental: Option<RawExperimental>,
}

#[derive(Deserialize)]
pub(crate) struct RawProvider {
    #[serde(rename = "id")]
    _id: Option<String>,
    pub name: Option<String>,
    pub env: Option<Vec<String>>,
    pub npm: Option<String>,
    pub api: Option<String>,
    #[serde(rename = "doc")]
    _doc: Option<String>,
    pub models: Option<IndexMap<String, RawModel>>,
}

/// Maps one provider after the other, so the raw form of all of them is never held at once.
struct Providers<'a> {
    wanted: Option<&'a Wanted>,
    refused: &'a mut Option<Error>,
}

impl<'de> DeserializeSeed<'de> for Providers<'_> {
    type Value = IndexMap<String, CatalogProvider>;

    fn deserialize<D: Deserializer<'de>>(self, input: D) -> Result<Self::Value, D::Error> {
        input.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Providers<'_> {
    type Value = IndexMap<String, CatalogProvider>;

    fn expecting(&self, text: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        text.write_str("a map")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
        let mut providers = IndexMap::new();
        while let Some((id, raw)) = entries.next_entry::<String, RawProvider>()? {
            match provider_from_raw(&id, raw, self.wanted) {
                Ok(Some(mapped)) => {
                    providers.insert(id, mapped);
                }
                Ok(None) => {}
                Err(error) => {
                    self.refused.get_or_insert(error);
                }
            }
        }
        Ok(providers)
    }
}

/// Where and why the text does not have the shape of the file.
fn mismatch(text: &str, wanted: Option<&Wanted>) -> Error {
    let value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            return catalog_error(
                CatalogSource::ModelsDev,
                &format!("schema mismatch at root: {error}"),
            );
        }
    };
    let seed = Providers {
        wanted,
        refused: &mut None,
    };
    let Err(Issue { path, message }) = json::read_seed(seed, value) else {
        return Error::internal("schema mismatch");
    };
    let path = if path.is_empty() { "root" } else { &path };
    catalog_error(
        CatalogSource::ModelsDev,
        &format!("schema mismatch at {path}: {message}"),
    )
}

/// The providers of the file, with all their models or only those that `wanted` covers.
pub(crate) fn parse_models_dev(
    text: &str,
    wanted: Option<&Wanted>,
) -> fl_base::Result<IndexMap<String, CatalogProvider>> {
    let mut refused = None;
    let mut input = serde_json::Deserializer::from_str(text);
    let seed = Providers {
        wanted,
        refused: &mut refused,
    };
    let parsed = seed
        .deserialize(&mut input)
        .and_then(|parsed| input.end().map(|()| parsed))
        // Naming the place costs time on every key, so it is looked up only after a failure.
        .map_err(|_| mismatch(text, wanted))?;
    match refused {
        Some(error) => Err(error),
        None => Ok(parsed),
    }
}
