//! Stored keys carry the destination they were entered for, so a changed address gets no old key.

use fl_base::hash::sha256_hex;
use fl_base::{Error, Result};
use serde::{Deserialize, Serialize};

use crate::schema::ProviderConfig;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Credential {
    version: u64,
    destination: String,
    value: String,
}

fn normalized(address: &str) -> Option<String> {
    let mut url = url::Url::parse(address).ok()?;
    let path = url.path();
    if path.len() > 1 && path.ends_with('/') {
        let trimmed = path.trim_end_matches('/');
        let trimmed = if trimmed.is_empty() { "/" } else { trimmed }.to_owned();
        url.set_path(&trimmed);
    }
    Some(url.into())
}

fn destination(parts: &[&str]) -> String {
    sha256_hex(serde_json::json!(parts).to_string().as_bytes())
}

fn provider_destination(provider: &ProviderConfig) -> Option<String> {
    let url = normalized(&provider.base_url)?;
    let proxy = provider.proxy.as_deref().unwrap_or_default();
    Some(destination(&[provider.protocol.as_str(), &url, proxy]))
}

fn bind(destination: String, value: &str) -> String {
    let credential = Credential {
        version: 1,
        destination,
        value: value.to_owned(),
    };
    serde_json::to_string(&credential).unwrap_or_default()
}

fn read(stored: Option<&str>, destination: &str) -> Option<String> {
    // Unbound values of older builds say nothing about their destination: kept, never sent.
    let credential: Credential = fl_base::json::from_str(stored?).ok()?;
    let ours = credential.version == 1 && credential.destination == destination;
    (ours && !credential.value.is_empty()).then_some(credential.value)
}

/// The stored form of a chat provider's key.
pub fn bind_provider_credential(provider: &ProviderConfig, value: &str) -> Result<String> {
    let destination = provider_destination(provider).ok_or_else(|| {
        Error::invalid(format!("invalid provider address: {}", provider.base_url))
    })?;
    Ok(bind(destination, value))
}

/// The key, when it was stored for this provider's destination.
pub fn read_provider_credential(provider: &ProviderConfig, stored: Option<&str>) -> Option<String> {
    read(stored, &provider_destination(provider)?)
}

/// A service outside the chat providers whose key is stored next to theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceKind {
    WebSearch,
    Images,
}

/// Where a service key is sent.
#[derive(Debug, Clone, Copy)]
pub struct Service<'a> {
    pub kind: ServiceKind,
    pub id: &'a str,
    pub base_url: &'a str,
    pub proxy: Option<&'a str>,
}

impl Service<'_> {
    fn destination(&self) -> String {
        let kind = match self.kind {
            ServiceKind::WebSearch => "web-search",
            ServiceKind::Images => "images",
        };
        let trimmed = fl_base::strings::trim(self.base_url);
        let url = normalized(trimmed).unwrap_or_else(|| trimmed.to_owned());
        destination(&[kind, self.id, &url, self.proxy.unwrap_or_default()])
    }
}

/// The stored form of a service key.
pub fn bind_service_credential(service: Service<'_>, value: &str) -> String {
    bind(service.destination(), value)
}

/// The key, when it was stored for this service's destination.
pub fn read_service_credential(service: Service<'_>, stored: Option<&str>) -> Option<String> {
    read(stored, &service.destination())
}
