//! The shape of `server.json`.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Input {
    pub description: Option<String>,
    pub is_required: Option<bool>,
    pub is_secret: Option<bool>,
    pub format: Option<String>,
    pub value: Option<String>,
    pub default: Option<String>,
    pub placeholder: Option<String>,
    pub choices: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub(crate) struct Templated {
    #[serde(flatten)]
    pub input: Input,
    pub variables: Option<HashMap<String, Input>>,
}

#[derive(Deserialize)]
pub(crate) struct KeyValue {
    pub name: String,
    #[serde(flatten)]
    pub value: Templated,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(crate) enum Argument {
    Positional {
        #[serde(rename = "valueHint")]
        value_hint: Option<String>,
        #[serde(flatten)]
        value: Templated,
    },
    Named {
        name: String,
        #[serde(flatten)]
        value: Templated,
    },
}

#[derive(Deserialize)]
pub(crate) struct Remote {
    #[serde(rename = "type")]
    pub kind: String,
    pub url: Option<String>,
    pub headers: Option<Vec<KeyValue>>,
    pub variables: Option<HashMap<String, Input>>,
}

#[derive(Deserialize)]
pub(crate) struct Transport {
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Package {
    pub registry_type: String,
    pub identifier: String,
    pub version: Option<String>,
    pub runtime_hint: Option<String>,
    pub transport: Option<Transport>,
    pub runtime_arguments: Option<Vec<Argument>>,
    pub package_arguments: Option<Vec<Argument>>,
    pub environment_variables: Option<Vec<KeyValue>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Server {
    pub name: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub website_url: Option<String>,
    #[serde(default)]
    pub remotes: Vec<Remote>,
    #[serde(default)]
    pub packages: Vec<Package>,
    #[serde(default)]
    pub icons: Value,
}

#[derive(Deserialize)]
pub(crate) struct Icon {
    pub src: String,
}

impl Server {
    pub fn valid(&self) -> bool {
        let named = |values: &[KeyValue]| values.iter().all(|value| !value.name.is_empty());
        let args = |list: &Option<Vec<Argument>>| {
            list.iter()
                .flatten()
                .all(|arg| !matches!(arg, Argument::Named { name, .. } if name.is_empty()))
        };
        !self.name.is_empty()
            && self
                .remotes
                .iter()
                .all(|remote| remote.headers.as_deref().is_none_or(named))
            && self.packages.iter().all(|package| {
                // A leading dash would be read by the runner as one of its own options.
                !package.identifier.is_empty()
                    && !package.identifier.starts_with('-')
                    && package.environment_variables.as_deref().is_none_or(named)
                    && args(&package.runtime_arguments)
                    && args(&package.package_arguments)
            })
    }
}
