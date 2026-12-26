//! Profile entries, sources and the state the window shows.

use fl_proto::check::{count, ensure, join, len, number, opt_number};
use fl_proto::model_choice::ModelChoice;
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::{TwinCandidate, TwinSourceId};

/// An accepted candidate.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinEntry {
    #[serde(flatten)]
    pub candidate: TwinCandidate,
    pub revision: u64,
    pub updated_at: String,
}

// By hand: the candidate is strict, so the two keys of the entry are taken out first.
impl<'de> Deserialize<'de> for TwinEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut map = serde_json::Map::deserialize(deserializer)?;
        let mut take = |key: &'static str| {
            map.shift_remove(key)
                .ok_or_else(|| D::Error::missing_field(key))
        };
        let (revision, updated_at) = (take("revision")?, take("updatedAt")?);
        Ok(TwinEntry {
            revision: u64::deserialize(revision).map_err(D::Error::custom)?,
            updated_at: String::deserialize(updated_at).map_err(D::Error::custom)?,
            candidate: TwinCandidate::deserialize(Value::Object(map)).map_err(D::Error::custom)?,
        })
    }
}

str_enum!(TwinSourceStatus {
    NotScanned = "not-scanned", Ready = "ready", Missing = "missing",
    Unsupported = "unsupported", Limited = "limited", Error = "error",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TwinSource {
    pub id: TwinSourceId,
    pub name: String,
    pub path: String,
    pub available: bool,
    pub sessions: u64,
    pub selected: bool,
    pub status: TwinSourceStatus,
    pub warnings: Vec<String>,
}

/// The price of one request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinCharge {
    #[serde(serialize_with = "number")]
    pub input: f64,
    #[serde(serialize_with = "number")]
    pub output: f64,
    #[serde(serialize_with = "number")]
    pub cached: f64,
    #[serde(serialize_with = "opt_number", skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinUsage {
    #[serde(serialize_with = "number")]
    pub input: f64,
    #[serde(serialize_with = "number")]
    pub output: f64,
    #[serde(serialize_with = "number")]
    pub cached: f64,
    #[serde(serialize_with = "opt_number", skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// Only ever `false`: no request was made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charges: Option<Vec<TwinCharge>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_requests: Option<u64>,
}

str_enum!(TwinTraceKind { Batch = "batch", Tool = "tool", Reasoning = "reasoning" });
str_enum!(
    #[derive(Default)]
    TwinTraceStatus { Running = "running", #[default] Done = "done", Error = "error" }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwinTraceStep {
    pub id: String,
    pub kind: TwinTraceKind,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default)]
    pub status: TwinTraceStatus,
}

str_enum!(TwinTrainingState {
    Idle = "idle", Reading = "reading", Learning = "learning", Ready = "ready",
    Cancelled = "cancelled", Error = "error",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TwinSample {
    pub source_id: TwinSourceId,
    pub session_id: String,
    pub quote: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TwinTraining {
    pub state: TwinTrainingState,
    pub message: String,
    pub sessions: u64,
    pub messages: u64,
    pub usage: TwinUsage,
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub samples: Option<Vec<TwinSample>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<Vec<TwinTraceStep>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinLimits {
    pub max_candidates: i64,
    pub max_profile_entries: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwinSnapshot {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub training_model: Option<ModelChoice>,
    pub sources: Vec<TwinSource>,
    pub candidates: Vec<TwinCandidate>,
    pub entries: Vec<TwinEntry>,
    pub training: TwinTraining,
    pub limits: TwinLimits,
}

impl Validate for TwinEntry {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.candidate.validate(path)?;
        ensure(
            self.revision >= 1,
            path,
            "revision",
            "Expected a positive number",
        )?;
        len(&self.updated_at, 1, 64, path, "updatedAt")
    }
}

impl Validate for TwinSource {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.name, 1, 100, path, "name")?;
        len(&self.path, 1, 1024, path, "path")?;
        self.warnings
            .iter()
            .try_for_each(|item| len(item, 1, 1000, path, "warnings"))
    }
}

fn not_negative(values: [f64; 4], path: &str) -> Result<(), Issue> {
    ensure(
        values.iter().all(|&v| v >= 0.0),
        path,
        "",
        "Expected a positive number",
    )
}

impl Validate for TwinUsage {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        not_negative(
            [
                self.input,
                self.output,
                self.cached,
                self.cost_usd.unwrap_or(0.0),
            ],
            path,
        )?;
        ensure(
            self.requested != Some(true),
            path,
            "requested",
            "Expected false",
        )?;
        self.charges.iter().flatten().try_for_each(|c| {
            not_negative(
                [c.input, c.output, c.cached, c.cost_usd.unwrap_or(0.0)],
                path,
            )
        })
    }
}

impl Validate for TwinTraceStep {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 100, path, "id")?;
        len(&self.label, 1, 300, path, "label")?;
        fl_proto::check::opt_len(&self.detail, 0, 500, path, "detail")
    }
}

impl Validate for TwinTraining {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.message, 0, 2000, path, "message")?;
        self.usage.validate(&join(path, "usage"))?;
        if let Some(samples) = &self.samples {
            count(samples.len(), 0, 16, path, "samples")?;
            for sample in samples {
                len(&sample.session_id, 1, 256, path, "sessionId")?;
                len(&sample.quote, 1, 4000, path, "quote")?;
            }
        }
        if let Some(trace) = &mut self.trace {
            count(trace.len(), 0, 40, path, "trace")?;
            trace.validate(&join(path, "trace"))?;
        }
        Ok(())
    }
}

impl Validate for TwinSnapshot {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.training_model.validate(&join(path, "trainingModel"))?;
        self.sources.validate(&join(path, "sources"))?;
        self.candidates.validate(&join(path, "candidates"))?;
        self.entries.validate(&join(path, "entries"))?;
        self.training.validate(&join(path, "training"))
    }
}

parsed!(
    TwinEntry,
    TwinSource,
    TwinUsage,
    TwinTraceStep,
    TwinSnapshot
);
