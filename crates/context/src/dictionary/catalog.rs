//! What a set of public definitions must hold, the bundled set and the download.

use std::sync::LazyLock;

use fl_base::{Error, Result, codes};
use fl_proto::Validate;
use fl_proto::dictionary::DictionaryCategory;

pub(super) const FILE_LIMIT: usize = 512 * 1024;

macro_rules! bundled {
    ($($name:literal),*) => {
        [$(include_str!(concat!("data/", $name, ".json"))),*]
    };
}

pub(super) static BUNDLED: LazyLock<Vec<DictionaryCategory>> = LazyLock::new(|| {
    let files = bundled!(
        "design",
        "ai-development",
        "ai-agents",
        "ai-benchmarks",
        "ai-models",
        "css-platform",
        "developer-tools",
        "infrastructure",
        "internet-culture",
        "mcp-ecosystem",
        "mobile-platforms",
        "product-business",
        "web-platform"
    );
    // The files are part of the build, so a broken one is a defect that the tests find.
    files
        .iter()
        .filter_map(|file| category(fl_base::json::from_str(file).ok()?).ok())
        .collect()
});

pub(super) fn invalid(message: impl std::fmt::Display) -> Error {
    Error::invalid(message.to_string())
}

pub(super) fn category(mut category: DictionaryCategory) -> Result<DictionaryCategory> {
    category.validate("").map_err(invalid)?;
    Ok(category)
}

pub(super) fn validate_categories(categories: &[DictionaryCategory]) -> Result<()> {
    let entries = categories.iter().flat_map(|category| &category.entries);
    let mut ids = std::collections::HashSet::new();
    let mut total = 0;
    for entry in entries {
        total += 1;
        if total > 5_000 || !ids.insert(&entry.id) {
            return Err(invalid(
                "Public dictionary exceeds its entry limit or contains duplicate ids",
            ));
        }
    }
    let names: std::collections::HashSet<_> = categories.iter().map(|c| &c.category).collect();
    if names.len() != categories.len() {
        return Err(invalid("Duplicate public dictionary category"));
    }
    Ok(())
}

pub(super) async fn download(url: String, limit: usize) -> Result<Vec<u8>> {
    let failed = |error: reqwest::Error| {
        // The innermost cause says what happened. The outer layers only name each other.
        let mut cause: &dyn std::error::Error = &error;
        while let Some(inner) = cause.source() {
            cause = inner;
        }
        Error::new(codes::IO, cause.to_string())
    };
    // Another part of the program may have installed it already.
    // The workspace builds TLS with ring only, which rustls marks as old for lacking PQ suites.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let _ = provider.install_default();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("flecten")
        .build()
        .map_err(failed)?;
    let mut response = client.get(url).send().await.map_err(failed)?;
    let status = response.status();
    if !status.is_success() {
        let status = status.as_u16();
        return Err(Error::new(
            codes::IO,
            format!("GitHub returned HTTP {status}"),
        ));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > limit {
            return Err(invalid("Dictionary category exceeds 512 KiB"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use fl_proto::dictionary::DictionaryIndex;

    use super::{BUNDLED, download, validate_categories};

    #[test]
    fn every_published_file_is_listed_and_bundled() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/dictionary/data");
        let index = std::fs::read(folder.join("index.json")).unwrap();
        let index: DictionaryIndex = serde_json::from_slice(&index).unwrap();
        let listed: BTreeSet<String> = index.categories.into_iter().collect();
        let files: BTreeSet<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != "index.json")
            .collect();
        let bundled = BUNDLED.iter().map(|c| format!("{}.json", c.category));
        assert_eq!(listed, files);
        assert_eq!(bundled.collect::<BTreeSet<_>>(), files);
        assert!(BUNDLED.iter().all(|category| !category.entries.is_empty()));
        validate_categories(&BUNDLED).unwrap();
    }

    #[tokio::test]
    async fn a_failed_download_names_the_cause() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let failed = download(format!("http://127.0.0.1:{port}/index.json"), 10).await;
        let message = failed.unwrap_err().message;
        assert!(!message.contains("index.json"), "{message}");
    }
}
