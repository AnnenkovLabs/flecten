//! Unpacks a zip held in memory: the body of a CRX or XPI file.

use std::fs;
use std::path::Path;

use fl_base::{Error, Result};

use crate::links::entry_path;
use crate::zip;

const MAX_ENTRIES: usize = 20_000;
const MAX_BYTES: u64 = 300 * 1024 * 1024;

/// `skip` drops entries by name before anything is written.
pub(crate) fn unpack_archive(
    data: &[u8],
    target: &Path,
    skip: &dyn Fn(&str) -> bool,
) -> Result<()> {
    let damaged = || Error::invalid("The archive is damaged.");
    let end = zip::find_end(data).ok_or_else(|| Error::invalid("This is not a zip archive."))?;
    if end.count > MAX_ENTRIES {
        return Err(Error::invalid("The archive has too many files."));
    }
    let central = data.get(end.start as usize..).ok_or_else(damaged)?;
    let mut total = 0;
    for entry in zip::entries(central, end.count).ok_or_else(damaged)? {
        let name = &entry.name;
        if name.ends_with('/') || skip(name) {
            continue;
        }
        let path = entry_path(target, name)?;
        if entry.is_link() {
            return Err(Error::invalid(format!("The archive holds a link: {name}")));
        }
        total += entry.size;
        if total > MAX_BYTES {
            return Err(Error::invalid("The archive unpacks to more than 300 MB."));
        }
        let content = zip::content(&entry, data, entry.offset as usize)?;
        let folder = path.parent().unwrap_or(target);
        fs::create_dir_all(folder).map_err(|error| Error::file("create", folder, error))?;
        fs::write(&path, content).map_err(|error| Error::file("write", &path, error))?;
    }
    Ok(())
}
