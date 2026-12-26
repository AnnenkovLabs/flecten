//! Whether telemetry runs and where it goes.

use fl_base::env::product_from;
use fl_config::HarnessConfig;
use url::Url;

use crate::Env;

const DEFAULT_POSTHOG_HOST: &str = "https://eu.i.posthog.com";

fn built_in(value: Option<&'static str>) -> &'static str {
    value.unwrap_or_default().trim()
}

pub(crate) fn build_commit() -> &'static str {
    built_in(option_env!("FLECTEN_BUILD_COMMIT"))
}

/// The telemetry settings after the environment and the build had their say.
#[derive(Debug, Clone)]
pub struct ResolvedPostHogSettings {
    pub enabled: bool,
    pub diagnostics: bool,
    pub usage: bool,
    pub disabled_by_env: bool,
    pub configured: bool,
    pub active: bool,
    pub api_key: String,
    pub host: String,
    pub batch_url: Option<String>,
    pub url_error: Option<&'static str>,
}

/// `DO_NOT_TRACK`, `FLECTEN_TELEMETRY`, test and headless runs.
pub fn is_telemetry_disabled_by_env(env: &Env) -> bool {
    let read = |name: &str| env(name);
    let word = |value: Option<String>| value.unwrap_or_default().trim().to_lowercase();
    if matches!(word(read("DO_NOT_TRACK")).as_str(), "1" | "true" | "yes") {
        return true;
    }
    match word(product_from("TELEMETRY", &read)).as_str() {
        "0" | "false" | "off" | "no" => return true,
        "1" | "true" | "on" => return false,
        _ => {}
    }
    let is = |name: &str, expected: &str| read(name).as_deref() == Some(expected);
    product_from("HEADLESS", &read).as_deref() == Some("1")
        || product_from("SMOKE", &read).as_deref() == Some("1")
        || is("CI", "true")
        || is("CI", "1")
        || is("NODE_ENV", "test")
        || is("BUN_ENV", "test")
}

/// HTTPS, or HTTP to this computer.
pub(crate) fn is_allowed_endpoint(url: &Url) -> bool {
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    url.scheme() == "https" || (url.scheme() == "http" && local)
}

/// The clean host and its batch address, or why the host cannot be used.
pub fn resolve_posthog_batch_url(raw_host: &str) -> Result<(String, String), &'static str> {
    let url = Url::parse(raw_host).map_err(|_| "Telemetry host is not a valid URL")?;
    if !is_allowed_endpoint(&url) {
        return Err("Telemetry requires HTTPS or a local endpoint");
    }
    if !url.username().is_empty() || url.password().is_some_and(|p| !p.is_empty()) {
        return Err("Telemetry host must not embed credentials");
    }
    let origin = url.origin().ascii_serialization();
    let path = url.path().strip_suffix('/').unwrap_or(url.path());
    let batch = if path.ends_with("/batch") || path.ends_with("/capture") {
        format!("{origin}{path}/")
    } else {
        format!("{origin}{path}/batch/")
    };
    Ok((format!("{origin}{path}"), batch))
}

/// Settings, environment and build values together.
pub fn resolve_posthog_settings(config: &HarnessConfig, env: &Env) -> ResolvedPostHogSettings {
    let read = |name: &str| env(name);
    let settings = &config.telemetry;
    let enabled = settings.enabled;
    let diagnostics = enabled && settings.diagnostics.unwrap_or(true);
    let usage = enabled && settings.usage.unwrap_or(true);
    let disabled_by_env = is_telemetry_disabled_by_env(env);
    let value = |name: &str| {
        product_from(name, &read)
            .or_else(|| read(name))
            .unwrap_or_default()
    };
    let filled = |text: String| (!text.trim().is_empty()).then(|| text.trim().to_owned());
    let api_key = filled(value("POSTHOG_API_KEY"))
        .unwrap_or_else(|| built_in(option_env!("FLECTEN_BUILD_POSTHOG_API_KEY")).to_owned());
    let raw_host = settings
        .endpoint
        .clone()
        .and_then(filled)
        .or_else(|| filled(value("POSTHOG_HOST")))
        .or_else(|| filled(built_in(option_env!("FLECTEN_BUILD_POSTHOG_HOST")).to_owned()))
        .unwrap_or_else(|| DEFAULT_POSTHOG_HOST.to_owned());
    let url = resolve_posthog_batch_url(&raw_host);
    let url_error = url.as_ref().err().copied();
    let (host, batch_url) = match url {
        Ok((host, batch)) => (host, Some(batch)),
        Err(_) => (raw_host, None),
    };
    let configured = !api_key.is_empty() && batch_url.is_some();
    ResolvedPostHogSettings {
        enabled,
        diagnostics,
        usage,
        disabled_by_env,
        configured,
        active: enabled && (diagnostics || usage) && !disabled_by_env && configured,
        api_key,
        host,
        batch_url,
        url_error,
    }
}
