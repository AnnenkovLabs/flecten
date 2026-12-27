//! The directory walk of the searches: ignore files, hidden entries, globs and file types as the
//! `rg` command line treats them.

use std::path::Path;

use fl_base::{Error, Result};
use ignore::WalkBuilder;
use ignore::overrides::OverrideBuilder;
use ignore::types::TypesBuilder;

/// Files that hold secrets or private copies and never reach the model through a search.
pub(crate) const SECRET_GLOBS: &[&str] = &[
    "!**/.flecten-migration/**",
    "!**/.flecten-scratch/**",
    "!**/secrets.json",
    "!**/.env",
    "!**/.env.*",
];

pub(crate) struct WalkOptions<'a> {
    pub hidden: bool,
    /// The user's glob, before the exclusions so that they win over it.
    pub glob: Option<&'a str>,
    pub excludes: Vec<String>,
    pub file_type: Option<&'a str>,
}

pub(crate) fn walker(root: &Path, options: &WalkOptions<'_>) -> Result<WalkBuilder> {
    let invalid = |error: ignore::Error| Error::invalid(error.to_string());
    let mut overrides = OverrideBuilder::new(root);
    for glob in options
        .glob
        .into_iter()
        .chain(options.excludes.iter().map(String::as_str))
    {
        overrides.add(glob).map_err(invalid)?;
    }
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(!options.hidden)
        .require_git(false)
        // Outside a repository, rules above the folder belong to something else.
        .parents(root.ancestors().any(|folder| folder.join(".git").exists()))
        .overrides(overrides.build().map_err(invalid)?);
    if let Some(file_type) = options.file_type {
        let mut types = TypesBuilder::new();
        types.add_defaults();
        types.select(file_type);
        builder.types(types.build().map_err(invalid)?);
    }
    Ok(builder)
}

/// The path below `root` with `/` on every system.
pub(crate) fn relative(root: &Path, path: &Path) -> String {
    let below = path.strip_prefix(root).unwrap_or(path);
    let text = below.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}
