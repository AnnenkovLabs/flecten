//! Whether a provider address looks like a resale gateway.

use serde::{Deserialize, Serialize};

use crate::check::{count, datetime, join, len, url};
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(GatewayKind { NewApi = "new-api", OneApi = "one-api", Unknown = "unknown" });
str_enum!(GatewayConfidence { Confirmed = "confirmed", Suspected = "suspected", Unknown = "unknown" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GatewayEvidence {
    pub id: String,
    pub source: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderGatewayInspection {
    pub gateway: GatewayKind,
    pub confidence: GatewayConfidence,
    pub evidence: Vec<GatewayEvidence>,
    pub checked_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProtection {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inspection: Option<ProviderGatewayInspection>,
}

impl Validate for ProviderGatewayInspection {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.evidence.len(), 0, 64, path, "evidence")?;
        for item in &self.evidence {
            len(&item.id, 0, 128, path, "evidence.id")?;
            len(&item.source, 0, 2048, path, "evidence.source")?;
            len(&item.detail, 0, 1024, path, "evidence.detail")?;
        }
        datetime(&self.checked_at, path, "checkedAt")
    }
}

impl Validate for ProviderProtection {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        if let Some(address) = &mut self.checked_base_url {
            url(address, path, "checkedBaseUrl")?;
        }
        self.inspection.validate(&join(path, "inspection"))
    }
}

parsed!(ProviderGatewayInspection, ProviderProtection);
