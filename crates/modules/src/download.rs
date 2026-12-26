//! Catalogs and packages from the web.

use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Error, Result, codes, hash, json, strings, task};
use fl_proto::module_marketplace::marketplace_url;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

use crate::manifest::inside;
use crate::package::{MAX_BYTES, ModulePackage, create_private, read_module, write_file};

const CATALOG_BYTES: usize = 2 * 1024 * 1024;
const PACKAGE_BYTES: usize = 45 * 1024 * 1024;
const MAX_FILES: usize = 5000;
const CATALOG_TIME: Duration = Duration::from_secs(15);
/// A large package on a slow connection takes minutes.
const PACKAGE_TIME: Duration = Duration::from_secs(10 * 60);

static CLIENT: LazyLock<Result<reqwest::Client>> = LazyLock::new(|| {
    // The workspace builds TLS with ring only, which rustls marks as old for lacking PQ suites. An
    // error only says that a provider is already installed.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        // A reviewed catalog cannot silently select another place to download from.
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            attempt.error("unexpected redirect")
        }))
        .user_agent("flecten")
        .build()
        .map_err(failed)
});

/// The JSON of a catalog.
pub(crate) async fn fetch_catalog(url: &str) -> Result<Value> {
    fetch(url, CATALOG_BYTES, CATALOG_TIME).await
}

/// Downloads a module and reads it as if it lay in a folder.
pub(crate) async fn download_module(url: &str) -> Result<ModulePackage> {
    let bundle = fetch(url, PACKAGE_BYTES, PACKAGE_TIME).await?;
    task::blocking("unpack module", Box::new(move || unpack(bundle))).await
}

async fn fetch(url: &str, limit: usize, time: Duration) -> Result<Value> {
    let mut url = url.to_owned();
    marketplace_url(&mut url, "", "")?;
    let client = CLIENT.as_ref().map_err(Clone::clone)?;
    let mut response = client.get(url).timeout(time).send().await.map_err(failed)?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let text = format!("Catalog request failed ({status}). Retry or check the catalog URL.");
        return Err(Error::new(codes::IO, text));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > limit {
            let text = "Marketplace response exceeds its size limit. Ask the publisher for a smaller package.";
            return Err(Error::invalid(text));
        }
        body.extend_from_slice(&chunk);
    }
    json::parse(&strings::lossy(body))
        .map_err(|_| Error::invalid("Catalog response is not valid JSON. Check the catalog URL."))
}

fn failed(error: reqwest::Error) -> Error {
    let text = match error.is_timeout() {
        true => "The server took too long to answer. Retry or check the catalog URL.".to_owned(),
        false => {
            let cause = std::error::Error::source(&error).map(|cause| format!(": {cause}"));
            format!("{error}{}", cause.unwrap_or_default())
        }
    };
    Error::new(codes::IO, text)
}

/// A module as one JSON document: its files in base64.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Bundle {
    schema_version: u64,
    files: IndexMap<String, String>,
}

/// A folder that is deleted with the handle.
struct Unpacked(PathBuf);

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn unpack(bundle: Value) -> Result<ModulePackage> {
    let bundle: Bundle = fl_base::json::read(bundle)?;
    if bundle.schema_version != 1 {
        return Err(Error::invalid("schemaVersion: Expected 1"));
    }
    bundle
        .files
        .keys()
        .try_for_each(|path| inside(path, "files", path))?;
    if bundle.files.len() > MAX_FILES {
        return Err(Error::invalid("Module exceeds 5000 files"));
    }
    let root = std::env::temp_dir().join(format!("flecten-marketplace-{}", hash::uuid()));
    create_private(&root, false).map_err(|error| Error::file("create", &root, error))?;
    let root = Unpacked(root);
    let mut size = 0;
    for (path, encoded) in &bundle.files {
        let bytes = STANDARD.decode(encoded);
        let bytes = bytes.map_err(|_| Error::invalid("Package contains invalid base64"))?;
        size += bytes.len() as u64;
        if size > MAX_BYTES {
            return Err(Error::invalid("Module exceeds 32 MiB"));
        }
        write_file(&root.0, path, &bytes)?;
    }
    read_module(&root.0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_package_is_unpacked_only_with_safe_paths_and_exact_base64() {
        let manifest = json!({
            "schemaVersion": 1, "name": "example", "version": "1", "description": "Example",
        });
        let manifest = STANDARD.encode(manifest.to_string());
        let bundle = |path: &str, content: &str| {
            let files = json!({ ".flecten-module/module.json": manifest, path: content });
            unpack(json!({ "schemaVersion": 1, "files": files }))
        };
        let module = bundle("guides/a.md", "SGk=").unwrap();
        assert_eq!(module.text("guides/a.md", 10).unwrap(), "Hi");
        assert!(!module.path.exists());
        for path in ["../a.md", "/a.md", "a\\b.md"] {
            assert!(
                bundle(path, "SGk=")
                    .unwrap_err()
                    .message
                    .contains("relative path")
            );
        }
        for content in ["SGk", "SGl=", "SGk=\n"] {
            let error = bundle("a.md", content).unwrap_err();
            assert_eq!(error.message, "Package contains invalid base64");
        }
    }
}
