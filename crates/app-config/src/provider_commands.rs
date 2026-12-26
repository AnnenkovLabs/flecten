use fl_base::json::JsonObject;
use fl_base::{Error, Result};
use serde_json::Value;

/// What `provider.test` checks: a saved provider or a draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderTestTarget {
    pub model: String,
    pub provider_id: Option<String>,
    pub draft_token: Option<String>,
}

const PROVIDER_TEST_FIELDS: [&str; 5] = ["type", "requestId", "providerId", "model", "draftToken"];

/// Reads a `provider.test` command, which may not carry a provider definition of its own.
pub fn parse_provider_test_command(command: &JsonObject) -> Result<ProviderTestTarget> {
    let fail = |message: String| Err(Error::invalid(message));
    if let Some(key) = command
        .keys()
        .find(|key| !PROVIDER_TEST_FIELDS.contains(&key.as_str()))
    {
        return fail(format!(
            "provider.test does not accept \"{key}\"; use providerId or draftToken"
        ));
    }
    let model = command.get("model").and_then(Value::as_str);
    let Some(model) = model.filter(|model| !fl_base::strings::trim(model).is_empty()) else {
        return fail("model is required".to_owned());
    };
    let text = |key: &str| match command.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone()).filter(|v| !v.is_empty())),
        Some(_) => Err(Error::invalid(format!("{key} must be a string"))),
    };
    let provider_id = text("providerId")?;
    let draft_token = text("draftToken")?;
    match (&provider_id, &draft_token) {
        (None, None) => fail("providerId or draftToken is required".to_owned()),
        (Some(_), Some(_)) => fail("use providerId or draftToken, not both".to_owned()),
        _ => Ok(ProviderTestTarget {
            model: model.to_owned(),
            provider_id,
            draft_token,
        }),
    }
}
