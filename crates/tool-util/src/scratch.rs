//! The scratch folder of a session: it persists between calls and restarts.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use fl_base::error::codes;
use fl_base::{Error, Result};

fn create(directory: &Path) -> std::io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(directory)
}

/// Makes the folder and its parent; never follows a link or a file put in their place.
pub fn prepare_scratch(path: Option<&Path>) -> Result<()> {
    let Some(path) = path else {
        return Ok(());
    };
    for directory in path.parent().into_iter().chain([path]) {
        let inspect = |error| Error::file("inspect", directory, error);
        let (info, refusal) = match fs::symlink_metadata(directory) {
            Ok(info) => (
                info,
                "Session scratch must be a real directory, not a symlink or file.",
            ),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                match create(directory) {
                    Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                        return Err(Error::file("create", directory, error));
                    }
                    _ => {}
                }
                (
                    fs::symlink_metadata(directory).map_err(inspect)?,
                    "Session scratch was replaced by a symlink or file.",
                )
            }
            Err(error) => return Err(inspect(error)),
        };
        if !info.is_dir() {
            return Err(Error::new(codes::PERMISSION_DENIED, refusal));
        }
    }
    Ok(())
}

/// The variables that point a command at the scratch folder.
pub fn scratch_environment(path: Option<&Path>, windows: bool) -> BTreeMap<String, String> {
    let Some(path) = path else {
        return BTreeMap::new();
    };
    let value = path.to_string_lossy();
    let extra: &[&str] = if windows { &["TEMP", "TMP"] } else { &[] };
    ["TMPDIR", "FLECTEN_SCRATCH"]
        .iter()
        .chain(extra)
        .map(|name| ((*name).to_owned(), value.clone().into_owned()))
        .collect()
}
