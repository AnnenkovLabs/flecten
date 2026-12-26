//! Options as the page gives them: the JSON form of WebAuthn, binary values in base64url.

use fl_base::{Error, Result, utf16};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
pub(super) struct Party {
    pub id: Option<String>,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct User {
    pub id: String,
    pub name: String,
    pub display_name: String,
}

#[derive(Deserialize)]
pub(super) struct Parameter {
    pub alg: f64,
}

#[derive(Deserialize)]
pub(super) struct Credential {
    pub id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CreateOptions {
    pub rp: Party,
    pub user: User,
    pub challenge: String,
    pub pub_key_cred_params: Vec<Parameter>,
    pub exclude_credentials: Option<Vec<Credential>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GetOptions {
    pub rp_id: Option<String>,
    pub challenge: String,
    pub allow_credentials: Option<Vec<Credential>>,
}

fn at_most(text: &str, max: usize, name: &str) -> Result<()> {
    if utf16::len(text) > max {
        return Err(Error::invalid(format!(
            "{name}: must have at most {max} characters"
        )));
    }
    Ok(())
}

fn bytes(text: &str, name: &str) -> Result<()> {
    if text.is_empty() {
        return Err(Error::invalid(format!("{name}: must not be empty")));
    }
    at_most(text, 1_400, name)
}

fn credentials(list: &Option<Vec<Credential>>, name: &str) -> Result<()> {
    let list = list.as_deref().unwrap_or_default();
    if list.len() > 200 {
        return Err(Error::invalid(format!(
            "{name}: must have at most 200 entries"
        )));
    }
    list.iter()
        .try_for_each(|credential| bytes(&credential.id, name))
}

impl CreateOptions {
    pub fn read(options: Value) -> Result<Self> {
        let options: Self = fl_base::json::read(options)?;
        at_most(options.rp.id.as_deref().unwrap_or_default(), 253, "rp.id")?;
        at_most(&options.rp.name, 500, "rp.name")?;
        bytes(&options.user.id, "user.id")?;
        at_most(&options.user.name, 500, "user.name")?;
        at_most(&options.user.display_name, 500, "user.displayName")?;
        bytes(&options.challenge, "challenge")?;
        credentials(&options.exclude_credentials, "excludeCredentials")?;
        let offered = &options.pub_key_cred_params;
        if offered.len() > 50 {
            return Err(Error::invalid(
                "pubKeyCredParams: must have at most 50 entries",
            ));
        }
        Ok(options)
    }
}

impl GetOptions {
    pub fn read(options: Value) -> Result<Self> {
        let options: Self = fl_base::json::read(options)?;
        at_most(options.rp_id.as_deref().unwrap_or_default(), 253, "rpId")?;
        bytes(&options.challenge, "challenge")?;
        credentials(&options.allow_credentials, "allowCredentials")?;
        Ok(options)
    }
}
