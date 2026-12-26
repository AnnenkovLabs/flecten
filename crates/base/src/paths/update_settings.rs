use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::strings::trim;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    Stable,
    #[default]
    Beta,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GithubRepo {
    pub owner: String,
    pub repo: String,
}

/// Where updates come from and what happens by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettings {
    pub channel: UpdateChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feed_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<GithubRepo>,
    pub auto_check: bool,
    pub auto_download: bool,
    pub install_on_quit: bool,
}

impl UpdateSettings {
    /// Takes each setting that has the right shape and the default for every other one.
    pub fn normalize(value: &Value) -> Self {
        let on = |key: &str| value[key].as_bool().unwrap_or(true);
        let feed_url = value["feedUrl"]
            .as_str()
            .map(trim)
            .filter(|url| !url.is_empty());
        let name = |key: &str| {
            value["github"][key]
                .as_str()
                .filter(|name| is_github_name(name))
                .map(str::to_owned)
        };
        Self {
            channel: UpdateChannel::deserialize(&value["channel"]).unwrap_or_default(),
            feed_url: feed_url.map(str::to_owned),
            github: name("owner")
                .zip(name("repo"))
                .map(|(owner, repo)| GithubRepo { owner, repo }),
            auto_check: on("autoCheck"),
            auto_download: on("autoDownload"),
            install_on_quit: on("installOnQuit"),
        }
    }
}

/// The name of a GitHub owner or repository.
pub fn is_github_name(value: &str) -> bool {
    value.len() <= 100
        && value.starts_with(|char: char| char.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}
