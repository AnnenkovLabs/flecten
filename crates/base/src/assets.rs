//! Prompts and schemas of the repository. A debug build reads them at each use, so an edit counts
//! without a build; a release holds them inside.

use std::borrow::Cow;
use std::path::Path;

/// The text of `prompts/<path>`: `prompt!("base.md")`, or `prompt!("base.md", trim)` without white
/// space at the ends.
#[macro_export]
macro_rules! prompt {
    ($path:literal) => {
        $crate::asset!("prompts", $path)
    };
    ($path:literal, trim) => {
        $crate::assets::trim($crate::prompt!($path))
    };
}

/// The text of `schemas/<path>`: `schema!("tools/read.json")`.
#[macro_export]
macro_rules! schema {
    ($path:literal) => {
        $crate::asset!("schemas", $path)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! asset {
    ($folder:literal, $path:literal) => {{
        #[cfg(debug_assertions)]
        let text = $crate::assets::read(env!("CARGO_MANIFEST_DIR"), $folder, $path);
        #[cfg(not(debug_assertions))]
        let text: ::std::borrow::Cow<'static, str> = ::std::borrow::Cow::Borrowed(include_str!(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $folder, "/", $path)
        ));
        text
    }};
}

/// Reads an asset for a debug build; `manifest` is the folder of the calling crate.
#[doc(hidden)]
pub fn read(manifest: &str, folder: &str, path: &str) -> Cow<'static, str> {
    let own = crate::paths::prompts_override().filter(|_| folder == "prompts");
    let own = own
        .map(|prompts| prompts.join(path))
        .filter(|file| file.is_file());
    let file = own.unwrap_or_else(|| [manifest, "..", "..", folder, path].iter().collect());
    read_file(&file).into()
}

fn read_file(path: &Path) -> String {
    // A missing asset is a mistake of the developer, which a release build finds at compile time.
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("Cannot read the asset {}: {error}", path.display()))
}

#[doc(hidden)]
pub fn trim(text: Cow<'static, str>) -> Cow<'static, str> {
    match text {
        Cow::Borrowed(text) => Cow::Borrowed(crate::strings::trim(text)),
        Cow::Owned(text) => Cow::Owned(crate::strings::trim(&text).to_owned()),
    }
}
