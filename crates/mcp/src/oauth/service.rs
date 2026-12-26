//! What a server and its sign-in service say about themselves.

use fl_base::Result;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use url::Url;

use super::http::{failed, parse_url};

/// What a server says about its sign-in, by RFC 9728.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(super) struct Resource {
    resource: String,
    #[serde(default)]
    pub authorization_servers: Vec<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
}

fn flag<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<bool, D::Error> {
    Ok(Value::deserialize(deserializer)? == Value::Bool(true))
}

/// What a sign-in service says about itself, by RFC 8414 or OpenID Connect Discovery.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(super) struct Metadata {
    pub issuer: String,
    pub authorization_endpoint: Url,
    pub token_endpoint: Url,
    pub registration_endpoint: Option<Url>,
    #[serde(default)]
    pub scopes_supported: Vec<String>,
    pub response_types_supported: Vec<String>,
    #[serde(default)]
    pub token_endpoint_auth_methods_supported: Vec<String>,
    pub code_challenge_methods_supported: Option<Vec<String>>,
    /// The service names itself in every answer to a sign-in.
    #[serde(default, deserialize_with = "flag")]
    pub authorization_response_iss_parameter_supported: bool,
}

/// The sign-in service of a server.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Service {
    pub address: Url,
    pub metadata: Option<Metadata>,
    pub resource: Option<Resource>,
    pub issuer: String,
}

/// `path` on the origin of `server`.
pub(super) fn at_root(path: &str, server: &Url) -> Url {
    let mut url = server.clone();
    url.set_path(path);
    url.set_query(None);
    url.set_fragment(None);
    url
}

impl Service {
    /// Saved credentials are bound to this name.
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The `resource` parameter: the server that the token is for.
    pub fn resource(&self, server: &Url) -> Result<Option<&str>> {
        let Some(resource) = self
            .resource
            .as_ref()
            .map(|resource| resource.resource.as_str())
        else {
            return Ok(None);
        };
        let described = parse_url(resource)?;
        let folder = |url: &Url| format!("{}/", url.path().trim_end_matches('/'));
        if described.origin() != server.origin() || !folder(server).starts_with(&folder(&described))
        {
            return Err(failed(format!(
                "Protected resource {resource} does not match expected {server} (or origin)"
            )));
        }
        Ok(Some(resource))
    }

    /// The scope to ask for: the wanted one, else everything that the server names.
    pub fn scope(&self, wanted: Option<String>) -> Option<String> {
        const OFFLINE: &str = "offline_access";
        let named = || {
            self.resource
                .as_ref()
                .map(|resource| resource.scopes_supported.join(" "))
        };
        let scope = wanted.or_else(named).filter(|scope| !scope.is_empty())?;
        let offers = self.metadata.as_ref().is_some_and(|metadata| {
            metadata
                .scopes_supported
                .iter()
                .any(|scope| scope == OFFLINE)
        });
        if offers && !scope.split(' ').any(|part| part == OFFLINE) {
            // Without it such a service gives no refresh token.
            return Some(format!("{scope} {OFFLINE}"));
        }
        Some(scope)
    }

    /// An address of the service, or its usual place when the service does not describe itself.
    pub fn endpoint(&self, named: fn(&Metadata) -> &Url, usual: &str) -> Url {
        self.metadata.as_ref().map_or_else(
            || at_root(usual, &self.address),
            |metadata| named(metadata).clone(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(server: &str, resource: &str) -> (Url, Service) {
        let resource = Resource {
            resource: resource.to_owned(),
            authorization_servers: Vec::new(),
            scopes_supported: vec!["a".into(), "b".into()],
        };
        let address = Url::parse("https://login.example").unwrap();
        let issuer = address.to_string();
        (
            Url::parse(server).unwrap(),
            Service {
                address,
                metadata: None,
                resource: Some(resource),
                issuer,
            },
        )
    }

    #[test]
    fn a_token_is_asked_only_for_the_server_itself() {
        for (server, resource, fits) in [
            ("https://a.example/mcp", "https://a.example/mcp", true),
            ("https://a.example/mcp/x", "https://a.example/mcp/", true),
            ("https://a.example/mcp", "https://a.example", true),
            ("https://a.example/mcp2", "https://a.example/mcp", false),
            ("https://a.example/mcp", "https://b.example/mcp", false),
        ] {
            let (server, service) = service(server, resource);
            assert_eq!(
                service.resource(&server).is_ok(),
                fits,
                "{server} {resource}"
            );
        }
    }

    #[test]
    fn the_wanted_scope_wins_over_the_named_ones() {
        let (_, service) = service("https://a.example", "https://a.example");
        assert_eq!(service.scope(None).as_deref(), Some("a b"));
        assert_eq!(service.scope(Some("c".into())).as_deref(), Some("c"));
    }
}
