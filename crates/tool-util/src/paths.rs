//! Where a path of a tool call points and whether that is inside the project.

use std::path::{Path, PathBuf};

use fl_base::error::codes;
use fl_base::paths::{resolve, resolve_from};
use fl_base::{Error, Result};
use fl_ports::expand_home;

pub use fl_base::paths::{display_path, is_inside};

/// Why Windows cannot hold a file of this name; `None` on other systems (`windows` false).
pub fn windows_reserved_path_error(input: &str, windows: bool) -> Option<String> {
    if !windows {
        return None;
    }
    for segment in input.split(['/', '\\']) {
        // Empty and dot segments, and drive prefixes such as `C:`.
        if matches!(segment, "" | "." | "..") || (segment.len() == 2 && segment.ends_with(':')) {
            continue;
        }
        if segment.ends_with([' ', '.']) {
            return Some(format!(
                "Invalid Windows path segment \"{segment}\": names cannot end with a space or dot."
            ));
        }
        let stem = segment.split('.').next().unwrap_or(segment).to_uppercase();
        let numbered = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|digit| matches!(digit.as_bytes(), [b'1'..=b'9']));
        if numbered || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
            return Some(format!(
                "Refusing reserved Windows device name \"{segment}\" in path \"{input}\"."
            ));
        }
    }
    None
}

/// The absolute path a tool argument names, from `cwd`, with `~` expanded.
pub fn resolve_tool_path(cwd: &Path, path: &str) -> PathBuf {
    resolve_from(&resolve(cwd), &expand_home(path))
}

/// The refusal for a path outside the project that came without a reason.
pub fn outside_why(
    cwd: &Path,
    path: &Path,
    why: Option<&str>,
    external_paths: &[PathBuf],
) -> Option<String> {
    let explained = why.is_some_and(|why| !fl_base::strings::trim(why).is_empty());
    if is_inside(cwd, path, external_paths) || explained {
        return None;
    }
    Some(format!(
        "path \"{}\" is outside the project; pass why",
        path.display()
    ))
}

/// `outside_why` as an error.
pub fn ensure_inside(
    cwd: &Path,
    path: &Path,
    why: Option<&str>,
    external_paths: &[PathBuf],
) -> Result<()> {
    match outside_why(cwd, path, why, external_paths) {
        Some(reason) => Err(Error::new(codes::PERMISSION_DENIED, reason)),
        None => Ok(()),
    }
}
