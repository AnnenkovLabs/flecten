//! Requests to a sign-in service: registering, and tokens for a code or for a refresh token.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fl_base::json::{JsonObject, js_f64_opt};
use fl_base::{Error, Result};
use reqwest::Method;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use url::form_urlencoded::{Serializer, byte_serialize};

use super::http::{Http, body, failed};
use super::service::Service;
use crate::problem::Failure;
use crate::web;

const MAX_ERROR: usize = 64 * 1024;

/// The code of an error that the service answered with, such as `invalid_grant`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Refused(pub String);

pub(super) fn is_refused(error: &Error, code: &str) -> bool {
    error
        .detail::<Refused>()
        .is_some_and(|refused| refused.0 == code)
}

/// Some services send the seconds as text.
fn seconds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<f64>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    })
}

/// Tokens as a service sends them and as they are saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Tokens {
    pub access_token: String,
    pub token_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(
        default,
        deserialize_with = "seconds",
        serialize_with = "js_f64_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub expires_in: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Only in saved tokens: the service that gave them, and when they run out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(
        rename = "expiresAt",
        default,
        serialize_with = "js_f64_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub expires_at: Option<f64>,
}

/// Flecten as a sign-in service knows it. The other fields of a registration are kept as they came.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Registration {
    pub client_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(flatten)]
    pub rest: JsonObject,
}

impl Registration {
    /// Whether the service would refuse a sign-in that comes back to `redirect`.
    pub fn is_for_another(&self, redirect: &str) -> bool {
        let addresses = self.rest.get("redirect_uris").and_then(Value::as_array);
        addresses.is_some_and(|list| !list.iter().any(|address| address == redirect))
    }

    fn auth_method(&self, supported: &[String]) -> &'static str {
        const METHODS: [&str; 3] = ["client_secret_basic", "client_secret_post", "none"];
        let allows = |method: &str| supported.iter().any(|known| known == method);
        let registered = self
            .rest
            .get("token_endpoint_auth_method")
            .and_then(Value::as_str);
        let registered = METHODS
            .into_iter()
            .find(|method| Some(*method) == registered);
        if let Some(method) = registered.filter(|method| supported.is_empty() || allows(method)) {
            return method;
        }
        let secret = self.client_secret.is_some();
        match supported {
            [] if secret => METHODS[0],
            [] => METHODS[2],
            _ if secret && allows(METHODS[0]) => METHODS[0],
            _ if secret && allows(METHODS[1]) => METHODS[1],
            _ if allows(METHODS[2]) || !secret => METHODS[2],
            _ => METHODS[1],
        }
    }
}

/// Registers Flecten with a service that lets anyone do so.
pub(super) async fn register(
    http: &Http,
    service: &Service,
    redirect: &str,
    scope: Option<&str>,
) -> Result<Registration> {
    let endpoint = match &service.metadata {
        Some(metadata) => metadata.registration_endpoint.clone().ok_or_else(|| {
            failed("Incompatible auth server: does not support dynamic client registration")
        })?,
        None => service.endpoint(|metadata| &metadata.token_endpoint, "/register"),
    };
    let mut metadata = json!({
        "client_name": "Flecten",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "application_type": "native"
    });
    if let Some(scope) = scope {
        metadata["scope"] = scope.into();
    }
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let sent = serde_json::to_vec(&metadata)?.into();
    let response = http
        .send(Method::POST, &endpoint, headers, Some(sent))
        .await?;
    let status = response.status();
    if !status.is_success() {
        let text = web::read_start(response, MAX_ERROR).await;
        let text = format!(
            "Dynamic Client Registration rejected (HTTP {}): {text}",
            status.as_u16()
        );
        return Err(failed(text));
    }
    let mut registration: Registration = body(response).await?;
    registration
        .rest
        .entry("redirect_uris")
        .or_insert_with(|| json!([redirect]));
    Ok(registration)
}

/// Sends a token request; `fields` hold the grant.
pub(super) async fn request_tokens(
    http: &Http,
    service: &Service,
    client: &Registration,
    resource: Option<&str>,
    fields: &[(&str, &str)],
) -> Result<Tokens> {
    let endpoint = service.endpoint(|metadata| &metadata.token_endpoint, "/token");
    if !web::is_private(&endpoint) {
        return Err(failed(format!(
            "Refusing to send credentials to non-https token endpoint '{endpoint}'. OAuth token requests MUST use TLS (localhost / *.localhost / 127.0.0.1 / ::1 are exempt)."
        )));
    }
    let mut fields = fields.to_vec();
    fields.extend(resource.map(|resource| ("resource", resource)));
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/x-www-form-urlencoded"),
    );
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    let supported = service
        .metadata
        .as_ref()
        .map(|metadata| &metadata.token_endpoint_auth_methods_supported);
    let secret = client.client_secret.as_deref();
    match client.auth_method(supported.map_or(&[][..], Vec::as_slice)) {
        "client_secret_basic" => {
            let secret = secret.filter(|secret| !secret.is_empty()).ok_or_else(|| {
                failed("client_secret_basic authentication requires a client_secret")
            })?;
            let credentials = basic_credentials(&client.client_id, secret);
            let mut value = HeaderValue::try_from(format!("Basic {credentials}"))
                .map_err(|_| failed("The client secret is not valid"))?;
            value.set_sensitive(true);
            headers.insert(AUTHORIZATION, value);
        }
        method => {
            fields.push(("client_id", &client.client_id));
            let secret = secret.filter(|_| method == "client_secret_post");
            fields.extend(secret.map(|secret| ("client_secret", secret)));
        }
    }
    let form = Serializer::new(String::new()).extend_pairs(fields).finish();
    let response = http
        .send(Method::POST, &endpoint, headers, Some(form.into()))
        .await?;
    let status = response.status();
    if !status.is_success() {
        let text = web::read_start(response, MAX_ERROR).await;
        let answer = fl_base::json::from_str(&text).unwrap_or_default();
        return Err(refusal(&answer).unwrap_or_else(|| {
            failed(format!(
                "HTTP {}: Invalid OAuth error response. Raw body: {text}",
                status.as_u16()
            ))
        }));
    }
    let answer: Value = body(response).await?;
    // Some services send errors with 200.
    if let Some(error) = refusal(&answer).filter(|_| answer.get("access_token").is_none()) {
        return Err(error);
    }
    let tokens: Tokens = fl_base::json::from_value(answer)
        .map_err(|error| failed(format!("Invalid OAuth answer: {error}")))?;
    if tokens.access_token.is_empty() {
        return Err(failed("Invalid OAuth answer: the access token is empty"));
    }
    Ok(tokens)
}

/// Id and secret for `Basic`, each written as a form value first, as RFC 6749 2.3.1 says.
fn basic_credentials(id: &str, secret: &str) -> String {
    let form = |text: &str| byte_serialize(text.as_bytes()).collect::<String>();
    STANDARD.encode(format!("{}:{}", form(id), form(secret)))
}

fn refusal(answer: &Value) -> Option<Error> {
    let code = answer.get("error")?.as_str()?;
    let text = answer
        .get("error_description")
        .and_then(Value::as_str)
        .unwrap_or(code);
    Some(failed(text).with_detail(Refused(code.to_owned())))
}

/// The error of a registration, which the person can go around by entering a client id. A service
/// that cannot be reached is another matter.
pub(super) fn registration_error(error: Error) -> Error {
    if Failure::of(&error) == Some(&Failure::Unreachable) {
        return error;
    }
    Failure::Registration.error(error.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(value: Value) -> Registration {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_client_proves_itself_in_a_way_that_the_service_supports() {
        let supported = |methods: &[&str]| {
            methods
                .iter()
                .map(|method| (*method).to_owned())
                .collect::<Vec<_>>()
        };
        let public = client(json!({"client_id": "a"}));
        let secret = client(json!({"client_id": "a", "client_secret": "s"}));
        let post = client(
            json!({"client_id": "a", "client_secret": "s", "token_endpoint_auth_method": "client_secret_post"}),
        );
        assert_eq!(public.auth_method(&[]), "none");
        assert_eq!(secret.auth_method(&[]), "client_secret_basic");
        assert_eq!(post.auth_method(&[]), "client_secret_post");
        assert_eq!(
            post.auth_method(&supported(&["client_secret_basic"])),
            "client_secret_basic"
        );
        assert_eq!(
            secret.auth_method(&supported(&["client_secret_post", "none"])),
            "client_secret_post"
        );
        assert_eq!(
            public.auth_method(&supported(&["client_secret_basic"])),
            "none"
        );
    }

    #[test]
    fn basic_credentials_keep_special_characters_apart() {
        let sent = STANDARD.decode(basic_credentials("a:b", "c+d %")).unwrap();
        assert_eq!(sent, b"a%3Ab:c%2Bd+%25");
    }

    #[test]
    fn a_registration_belongs_to_its_redirect() {
        let known = client(json!({"client_id": "a", "redirect_uris": ["http://127.0.0.1:1/x"]}));
        assert!(known.is_for_another("http://127.0.0.1:2/x"));
        assert!(!known.is_for_another("http://127.0.0.1:1/x"));
        assert!(!client(json!({"client_id": "a"})).is_for_another("http://127.0.0.1:2/x"));
    }
}
