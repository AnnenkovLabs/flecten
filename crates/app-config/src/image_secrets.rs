use fl_base::{Error, Result};
use fl_config::HarnessConfig;
use fl_images::{image_key_env, image_service_name, resolve_image_service};
use fl_proto::image_generation::{
    IMAGE_SERVICES, ImageKeySource, ImageServiceConfig, ImageServiceInfo, ImagesConfig,
    image_protocol_of, image_secret_key, image_service_address,
};
use fl_provider_runtime::resolve_api_key;
use indexmap::IndexSet;

use crate::SECRET_MASK;
use crate::secret_collect::{Secrets, add_secret_headers};
use crate::secret_mask::mask_values;
use crate::secret_merge::{merge_values, reject_masked};

pub(crate) fn sanitize_images(images: Option<&mut ImagesConfig>) {
    for entry in images.into_iter().flat_map(|c| c.services.values_mut()) {
        entry.api_key = None;
        mask_values(&mut entry.headers);
    }
}

fn same_destination(id: &str, input: &ImageServiceConfig, previous: &ImageServiceConfig) -> bool {
    image_protocol_of(id, Some(input)) == image_protocol_of(id, Some(previous))
        && image_service_address(id, Some(input)) == image_service_address(id, Some(previous))
        && input.provider.as_deref().unwrap_or("") == previous.provider.as_deref().unwrap_or("")
        && input.proxy.as_deref().unwrap_or("") == previous.proxy.as_deref().unwrap_or("")
}

/// A saved key and saved headers survive an edit only while they still go to the same address.
pub(crate) fn merge_image_secrets(
    input: Option<&mut ImagesConfig>,
    current: Option<&ImagesConfig>,
    clear: &[String],
) -> Result<()> {
    for (id, entry) in input.into_iter().flat_map(|c| c.services.iter_mut()) {
        let label = format!("image service \"{id}\"");
        let previous = current.and_then(|c| c.services.get(id));
        let same = previous.filter(|previous| same_destination(id, entry, previous));
        let saved = same
            .and_then(|p| p.api_key.clone())
            .filter(|k| !k.is_empty());
        let typed = entry.api_key.take().filter(|k| !k.is_empty());
        if typed.as_deref() == Some(SECRET_MASK) && saved.is_none() {
            return Err(Error::invalid(format!(
                "{label}: enter the API key again after changing its address"
            )));
        }
        let headers = format!("{label} headers");
        if same.is_none() {
            reject_masked(&headers, &entry.headers)?;
        }
        entry.headers = merge_values(&headers, &entry.headers, same.map(|p| &p.headers))?;
        entry.api_key = if clear.contains(&image_secret_key(id)) {
            None
        } else {
            typed.filter(|k| k != SECRET_MASK).or(saved)
        };
    }
    Ok(())
}

fn service_ids(images: Option<&ImagesConfig>) -> IndexSet<String> {
    let own = images.into_iter().flat_map(|c| c.services.keys().cloned());
    IMAGE_SERVICES
        .iter()
        .map(|s| s.id.to_owned())
        .chain(own)
        .collect()
}

fn env_value(id: &str, entry: Option<&ImageServiceConfig>) -> Option<String> {
    let value = std::env::var(image_key_env(id, entry)?).ok()?;
    Some(fl_base::strings::trim(&value).to_owned()).filter(|value| !value.is_empty())
}

pub(crate) fn collect_image_secrets(images: Option<&ImagesConfig>, values: &mut Secrets) {
    for id in service_ids(images) {
        let entry = images.and_then(|c| c.services.get(&id));
        if let Some(entry) = entry {
            values.extend(entry.api_key.clone().filter(|key| !key.is_empty()));
            add_secret_headers(values, Some(&entry.headers));
        }
        values.extend(env_value(&id, entry));
    }
}

/// The image services as the settings screen lists them.
pub fn image_service_views(config: &HarnessConfig) -> Vec<ImageServiceInfo> {
    let images = config.images.as_ref();
    let view = |id: String| {
        let entry = images.and_then(|c| c.services.get(&id));
        let protocol = image_protocol_of(&id, entry)?;
        let key_source = if entry.is_some_and(|e| e.provider.is_some()) {
            ImageKeySource::Provider
        } else if env_value(&id, entry).is_some() {
            ImageKeySource::Env
        } else if entry.is_some_and(|e| e.api_key.as_deref().is_some_and(|k| !k.is_empty())) {
            ImageKeySource::Stored
        } else {
            ImageKeySource::None
        };
        Some(ImageServiceInfo {
            name: image_service_name(&id, entry),
            protocol,
            key_source,
            ready: resolve_image_service(config, &id, &resolve_api_key).is_ok(),
            id,
        })
    };
    service_ids(images).into_iter().filter_map(view).collect()
}
