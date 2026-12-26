//! The folders of the system for temporary files, which every session may use.

use std::path::{Path, PathBuf};

use fl_base::paths::{canonical_path, resolve, temp_dir};
use fl_base::{env, strings};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};

/// The temporary folders of this computer, each as it is named and as its links resolve.
pub fn default_temp_paths() -> Vec<String> {
    let variables: &[&str] = if cfg!(windows) {
        &["TEMP", "TMP"]
    } else {
        &["TMPDIR"]
    };
    let fixed: &[&str] = if cfg!(windows) {
        &[]
    } else if cfg!(target_os = "macos") {
        &["/tmp", "/private/tmp"]
    } else {
        &["/tmp"]
    };
    let named = variables.iter().filter_map(|name| env::text(name));
    let fixed = fixed.iter().map(|path| (*path).to_owned());
    let system = temp_dir().to_string_lossy().into_owned();
    unique(
        std::iter::once(system).chain(named).chain(fixed).collect(),
        &|path| canonical_path(path).ok(),
    )
}

/// Rules that open the temporary folders.
pub fn default_temp_permission_rules() -> Vec<PermissionRule> {
    let open = |path| PermissionRule {
        path_prefix: Some(path),
        note: Some("Default OS temporary directory".into()),
        ..PermissionRule::new(PermissionAction::ExternalPath, PermissionPolicy::Allow)
    };
    default_temp_paths().into_iter().map(open).collect()
}

fn unique(names: Vec<String>, canonical: &dyn Fn(&Path) -> Option<PathBuf>) -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    for name in names
        .iter()
        .map(|name| strings::trim(name))
        .filter(|name| !name.is_empty())
    {
        let path = Path::new(name);
        for root in [Some(resolve(path)), canonical(path)].into_iter().flatten() {
            let root = root.to_string_lossy().into_owned();
            let is_same = |known: &String| {
                *known == root || (cfg!(windows) && known.to_lowercase() == root.to_lowercase())
            };
            if !roots.iter().any(is_same) {
                roots.push(root);
            }
        }
    }
    roots
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::PathBuf;

    #[test]
    fn a_folder_is_named_once_by_its_name_and_once_by_its_target() {
        let names = ["/var/folders/T", "/var/folders/T/", " ", "/tmp"]
            .map(String::from)
            .to_vec();
        let roots = super::unique(names, &|path| {
            Some(PathBuf::from("/private").join(path.strip_prefix("/").ok()?))
        });
        assert_eq!(
            roots,
            [
                "/var/folders/T",
                "/private/var/folders/T",
                "/tmp",
                "/private/tmp"
            ]
        );
        assert_eq!(super::unique(vec!["/tmp".into()], &|_| None), ["/tmp"]);
    }
}
