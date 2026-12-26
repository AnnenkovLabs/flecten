use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_config::HarnessConfig;
use fl_images::{
    ContextOptions, ImageContext, list_image_models, network_problem, resolve_image_service,
};
use fl_proto::Validate;
use fl_proto::image_generation::{ImageModelsResult, ImagesConfig};
use fl_provider_runtime::resolve_api_key;
use serde_json::Value;

use crate::{config_secrets, merge_secrets, redact_secrets, sandbox_for};

const LIST_TIMEOUT: Duration = Duration::from_secs(20);

fn edited(current: &HarnessConfig, images: Value) -> Result<HarnessConfig> {
    let mut images: ImagesConfig = fl_base::json::from_value(images)?;
    images
        .validate("images")
        .map_err(|issue| Error::invalid(format!("{} {}", issue.path, issue.message)))?;
    let mut config = current.clone();
    config.images = Some(images);
    merge_secrets(&config, current, &[])
}

async fn list(config: &HarnessConfig, cwd: &Path, id: &str) -> Result<ImageModelsResult> {
    // The key may come from a command, which blocks.
    let (settings, wanted) = (config.clone(), id.to_owned());
    let resolve = move || resolve_image_service(&settings, &wanted, &resolve_api_key);
    let service = fl_base::task::blocking("resolve image service", Box::new(resolve)).await?;
    let sandbox = sandbox_for(config, cwd);
    let context = ImageContext::new(ContextOptions {
        signal: Abort::timeout(LIST_TIMEOUT),
        proxy: service.proxy.clone(),
        network_problem: Arc::new(move |url| network_problem(url, sandbox.as_deref())),
        report: Arc::new(|_| {}),
    });
    let listed = list_image_models(&service, &context).await?;
    Ok(ImageModelsResult {
        ok: true,
        message: String::new(),
        checked: listed.checked,
        models: listed.models,
    })
}

/// Checks a service from Settings, saved or still being edited, and lists its models for free.
pub async fn image_models(
    command: &Value,
    current: &HarnessConfig,
    cwd: &Path,
) -> Result<ImageModelsResult> {
    let Some(id) = command.get("service").and_then(Value::as_str) else {
        return Err(Error::invalid("service is required"));
    };
    let (config, failure) = match command.get("images").map(|i| edited(current, i.clone())) {
        Some(Ok(config)) => (config, None),
        Some(Err(error)) => (current.clone(), Some(error)),
        None => (current.clone(), None),
    };
    let found = match failure {
        Some(error) => Err(error),
        None => list(&config, cwd, id).await,
    };
    Ok(found.unwrap_or_else(|error| ImageModelsResult {
        ok: false,
        message: redact_secrets(&error.message, &config_secrets(&config)),
        checked: true,
        models: Vec::new(),
    }))
}
