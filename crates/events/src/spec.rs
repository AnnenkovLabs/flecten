//! A task written down with what proves it done.

use fl_proto::str_enum;
use serde::{Deserialize, Serialize};

/// One thing that has to hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Criterion {
    pub id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

str_enum!(SourceIndependence { Normal = "normal", Strict = "strict" });

/// How well claims must be sourced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRules {
    pub min: u32,
    pub independence: SourceIndependence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_age_days: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    pub goal: String,
    pub non_goals: Vec<String>,
    pub criteria: Vec<Criterion>,
    pub voice: String,
    pub gates: Vec<String>,
    pub questions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<SourceRules>,
}
