//! Finding the sign-in service of a server.

use fl_base::Result;
use reqwest::StatusCode;
use url::Url;

use super::http::{Http, body, failed, parse_url};
use super::service::{Metadata, Resource, Service, at_root};
use crate::problem::Failure;

fn well_known(kind: &str, server: &Url) -> Url {
    let mut url = server.clone();
    url.set_fragment(None);
    url.set_path(&format!(
        "/.well-known/{kind}{}",
        server.path().trim_end_matches('/')
    ));
    url
}

/// Whether the next place may hold what this one does not.
fn is_missing(status: StatusCode) -> bool {
    !status.is_success() && (!status.is_server_error() || status == StatusCode::BAD_GATEWAY)
}

/// `given` is the address that the server named itself.
async fn resource(http: &Http, given: Option<&Url>) -> Result<Resource> {
    const KIND: &str = "oauth-protected-resource";
    let mut places: Vec<Url> = given.cloned().into_iter().collect();
    places.push(well_known(KIND, &http.server));
    if http.server.path() != "/" {
        places.push(at_root(&format!("/.well-known/{KIND}"), &http.server));
    }
    for place in places {
        let response = http.get(&place).await?;
        if is_missing(response.status()) {
            continue;
        }
        if !response.status().is_success() {
            break;
        }
        return body(response).await;
    }
    Err(failed("The server does not describe its sign-in"))
}

async fn metadata(http: &Http, issuer: &str, address: &Url) -> Result<Option<Metadata>> {
    let path = address.path().trim_end_matches('/');
    let mut places = vec![
        at_root(
            &format!("/.well-known/oauth-authorization-server{path}"),
            address,
        ),
        at_root(&format!("/.well-known/openid-configuration{path}"), address),
    ];
    if !path.is_empty() {
        places.push(at_root(
            &format!("{path}/.well-known/openid-configuration"),
            address,
        ));
    }
    for place in places {
        let response = http.get(&place).await?;
        let status = response.status();
        if is_missing(status) {
            continue;
        }
        if !status.is_success() {
            let text = format!(
                "HTTP {} trying to load OAuth metadata from {place}",
                status.as_u16()
            );
            return Err(failed(text));
        }
        let metadata: Metadata = body(response).await?;
        // Another issuer would get the credentials of this one.
        let named = metadata.issuer.trim_end_matches('/');
        if !is_issuer(named, issuer.trim_end_matches('/')) {
            return Err(failed(format!(
                "Issuer mismatch in authorization server metadata (RFC 8414 §3.3): expected {issuer:?}, received {:?}",
                metadata.issuer
            )));
        }
        return Ok(Some(metadata));
    }
    Ok(None)
}

/// Whether `named` is the issuer `asked` for. Entra answers for every tenant at once with
/// `{tenantid}` in the place of the one that was asked for.
pub(super) fn is_issuer(named: &str, asked: &str) -> bool {
    if named == asked {
        return true;
    }
    let Some((head, tail)) = named.split_once("{tenantid}") else {
        return false;
    };
    let tenant = asked
        .strip_prefix(head)
        .and_then(|rest| rest.strip_suffix(tail));
    tenant.is_some_and(|tenant| !tenant.is_empty() && !tenant.contains('/'))
}

/// Asks the server for its sign-in service, and the service for its addresses. A server that says
/// nothing is its own service.
pub(super) async fn discover(http: &Http, given: Option<&Url>) -> Result<Service> {
    let resource = match resource(http, given).await {
        Ok(resource) => Some(resource),
        Err(error) if Failure::of(&error) == Some(&Failure::Unreachable) => return Err(error),
        Err(_) => None,
    };
    let named = resource
        .as_ref()
        .and_then(|resource| resource.authorization_servers.first());
    let issuer = named
        .cloned()
        .unwrap_or_else(|| at_root("/", &http.server).into());
    let address = parse_url(&issuer)?;
    let metadata = metadata(http, &issuer, &address).await?;
    let issuer = metadata
        .as_ref()
        .map_or(issuer, |metadata| metadata.issuer.clone());
    Ok(Service {
        address,
        metadata,
        resource,
        issuer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issuer_may_stand_for_every_tenant() {
        let template = "https://login.example/{tenantid}/v2.0";
        assert!(is_issuer(template, "https://login.example/common/v2.0"));
        assert!(!is_issuer(template, "https://login.example/a/b/v2.0"));
        assert!(!is_issuer(template, "https://other.example/common/v2.0"));
        assert!(!is_issuer("https://a.example", "https://a.example/tenant"));
    }

    #[test]
    fn well_known_addresses_keep_the_path_and_the_query() {
        let server = Url::parse("https://a.example/mcp/?key=1#x").unwrap();
        assert_eq!(
            well_known("oauth-protected-resource", &server).as_str(),
            "https://a.example/.well-known/oauth-protected-resource/mcp?key=1"
        );
    }
}
