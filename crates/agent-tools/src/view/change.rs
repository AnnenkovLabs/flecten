//! Reading one setting from the config and writing a new value into a copy of it.

use fl_base::{Error, Result};
use fl_config::{HarnessConfig, model_choice_error, validate_config};
use fl_proto::model_choice::ModelChoice;
use serde_json::{Map, Value};

use super::settable::{Kind, NO_MAXIMUM, Setting, Unset, efforts};

/// What the caller asked to set.
#[derive(Default)]
pub(super) struct Change {
    pub(super) value: Option<String>,
    pub(super) provider: Option<String>,
    pub(super) model: Option<String>,
}

fn at<'a>(config: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(config, |node, key| node.get(key))
}

pub(super) fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => fl_base::json::stringify(other),
    }
}

fn filled<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str().filter(|text| !text.is_empty())
}

/// The value as `settings_read` prints it and `currentValue` must repeat it.
pub(super) fn current(config: &Value, setting: &Setting) -> String {
    let value = at(config, &setting.path());
    if let Kind::Model { .. } = setting.kind {
        let pair = value.unwrap_or(&Value::Null);
        return match filled(pair, "model") {
            Some(model) => {
                let provider = filled(pair, "provider").or_else(|| filled(config, "provider"));
                format!("{}/{model}", provider.unwrap_or_default())
            }
            None => "default".to_owned(),
        };
    }
    value.map_or_else(|| setting.fallback.unwrap_or("default").to_owned(), plain)
}

fn can_reset(setting: &Setting) -> bool {
    setting.removable || matches!(setting.kind, Kind::Model { unset, .. } if unset != Unset::Never)
}

pub(super) fn allowed(setting: &Setting) -> String {
    let reset = if can_reset(setting) {
        ", or default"
    } else {
        ""
    };
    match setting.kind {
        Kind::Choice(options) => format!("{}{reset}", options.join(", ")),
        Kind::Effort => format!("{}{reset}", efforts().join(", ")),
        Kind::Flag => "true or false".to_owned(),
        Kind::Number(min, NO_MAXIMUM) => format!("a whole number from {min}{reset}"),
        Kind::Number(min, max) => format!("a whole number from {min} to {max}{reset}"),
        Kind::Model { .. } => format!("provider and model of a configured model{reset}"),
        Kind::Text => "text".to_owned(),
    }
}

pub(super) fn requested(setting: &Setting, change: &Change) -> String {
    match (&change.value, setting.kind) {
        (None, Kind::Model { .. }) => format!(
            "{}/{}",
            change.provider.as_deref().unwrap_or("undefined"),
            change.model.as_deref().unwrap_or("undefined")
        ),
        (value, _) => value.clone().unwrap_or_default(),
    }
}

fn parsed(setting: &Setting, raw: &str) -> Option<Value> {
    match setting.kind {
        Kind::Flag => match raw {
            "true" => Some(true.into()),
            "false" => Some(false.into()),
            _ => None,
        },
        Kind::Number(min, max) => {
            let text = fl_base::strings::trim(raw);
            let number = text
                .parse::<f64>()
                .ok()
                .filter(|number| number.fract() == 0.0)?;
            (number >= min as f64 && number <= max as f64).then(|| (number as i64).into())
        }
        Kind::Choice(options) => options.contains(&raw).then(|| raw.into()),
        Kind::Effort => efforts().contains(&raw).then(|| raw.into()),
        Kind::Text | Kind::Model { .. } => (!raw.is_empty()).then(|| raw.into()),
    }
}

fn configured(config: &HarnessConfig, provider: &str, model: &str) -> Option<String> {
    let Some(known) = config.providers.get(provider) else {
        return Some(format!("unknown provider: {provider}"));
    };
    let entry = known.models.get(model);
    if entry.is_none() && !known.models.is_empty() {
        return Some(format!("unknown model for {provider}: {model}"));
    }
    entry
        .filter(|entry| entry.disabled == Some(true))
        .map(|_| format!("model is disabled: {model}"))
}

fn object(value: &mut Value) -> &mut Map<String, Value> {
    if !value.is_object() {
        *value = Value::Object(Map::new());
    }
    #[allow(clippy::expect_used, reason = "made an object above")]
    value.as_object_mut().expect("an object")
}

fn typed(config: &Value) -> Result<HarnessConfig> {
    Ok(fl_base::json::read(config.clone())?)
}

/// A copy of the config with that one setting changed, checked as a whole.
pub(super) fn changed(config: &Value, setting: &Setting, change: &Change) -> Result<Value> {
    let key = setting.key;
    let wrong = || Error::invalid(format!("{key} takes {}.", allowed(setting)));
    let mut path = setting.path();
    let reset = change.value.as_deref() == Some("default") && can_reset(setting);
    let model = match setting.kind {
        Kind::Model { unset, role } => Some((unset, role)),
        _ => None,
    };
    // A pair that is kept or blanked lives at the path itself; anything else is its last key.
    let last = match model {
        Some((Unset::Never | Unset::Blank, _)) => None,
        _ => path.pop(),
    };
    let mut next = config.clone();
    let mut node = &mut next;
    for step in &path {
        node = object(node)
            .entry((*step).to_owned())
            .or_insert(Value::Null);
    }
    let node = object(node);
    if let Some((unset, role)) = model {
        let provider = change.provider.clone().unwrap_or_default();
        let name = change.model.clone().unwrap_or_default();
        if !reset {
            if provider.is_empty() || name.is_empty() || change.value.is_some() {
                return Err(wrong());
            }
            let settings = typed(config)?;
            let problem = if role {
                let choice = ModelChoice {
                    provider: provider.clone(),
                    model: name.clone(),
                    variant: None,
                    reasoning: None,
                };
                model_choice_error(&settings.providers, &choice)
            } else {
                configured(&settings, &provider, &name)
            };
            if let Some(problem) = problem {
                return Err(Error::invalid(format!(
                    "{key}: {problem}. See settings_read section models."
                )));
            }
        }
        match (unset, last) {
            (Unset::Remove, Some(last)) if reset => {
                node.shift_remove(last);
            }
            (Unset::Remove, Some(last)) => {
                node.insert(
                    last.to_owned(),
                    serde_json::json!({"provider": provider, "model": name}),
                );
            }
            _ => {
                node.shift_remove("variant");
                // The main reasoning level is a setting of its own; the others describe the old
                // model.
                if !path.is_empty() {
                    node.shift_remove("reasoning");
                }
                let (provider, name) = if reset {
                    (String::new(), String::new())
                } else {
                    (provider, name)
                };
                node.insert("provider".into(), provider.into());
                node.insert("model".into(), name.into());
            }
        }
    } else if let Some(last) = last {
        if reset {
            node.shift_remove(last);
        } else {
            let value = change.value.as_deref().and_then(|raw| parsed(setting, raw));
            node.insert(last.to_owned(), value.ok_or_else(wrong)?);
        }
    }
    typed(&next)
        .and_then(|mut settings| validate_config(&mut settings))
        .map_err(|error| Error::invalid(format!("{key} was not accepted: {}", error.message)))?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::super::settable::find;
    use super::*;

    fn config() -> Value {
        serde_json::to_value(fl_config::default_config()).unwrap_or_default()
    }

    fn value(text: &str) -> Change {
        Change {
            value: Some(text.to_owned()),
            ..Change::default()
        }
    }

    #[test]
    fn changes_one_setting_and_refuses_what_does_not_fit() {
        let before = config();
        let setting = find("sessions.maxConcurrent").expect("listed");
        let after = changed(&before, setting, &value("7")).expect("valid");
        assert_eq!(current(&after, setting), "7");
        assert!(changed(&before, setting, &value("99")).is_err());
        assert!(changed(&before, setting, &value("")).is_err());
    }

    #[test]
    fn a_model_setting_takes_a_known_pair_only() {
        let before = config();
        let setting = find("conversation.talker").expect("listed");
        let unknown = Change {
            provider: Some("nobody".into()),
            model: Some("x".into()),
            value: None,
        };
        assert!(changed(&before, setting, &unknown).is_err());
        let reset = changed(&before, setting, &value("default")).expect("valid");
        assert_eq!(current(&reset, setting), "default");
    }
}
