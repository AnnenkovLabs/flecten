//! What builds need from outside the project: package caches, installed tools and the graphics card.

use std::path::{Path, PathBuf};

use fl_base::paths::canonical_existing_path;

/// Folders below the home folder where package managers keep what they downloaded. Nothing in them
/// is a setting or a key, and a command may add to them. One that does not exist yet stays closed.
const CACHES: [&str; 18] = [
    ".npm",
    ".cargo/registry",
    ".cargo/git",
    "go/pkg/mod",
    ".bun/install/cache",
    ".gradle/caches",
    ".m2/repository",
    ".local/share/pnpm/store",
    ".cache/pip",
    ".cache/uv",
    ".cache/go-build",
    ".cache/yarn",
    ".cache/pnpm",
    ".cache/node-gyp",
    "Library/Caches/pip",
    "Library/Caches/go-build",
    "Library/Caches/Yarn",
    "Library/pnpm/store",
];

/// Tools that people install below the home folder on macOS, where a command sees only what is
/// listed. Files with keys, such as `.cargo/credentials.toml`, are not among them.
const HOME_TOOLS: [&str; 16] = [
    ".cargo/bin",
    ".cargo/config.toml",
    ".cargo/env",
    ".rustup",
    ".nvm",
    ".volta",
    ".fnm",
    ".bun/bin",
    ".deno/bin",
    ".pyenv",
    ".rbenv",
    ".asdf",
    ".local/bin",
    ".local/share/mise",
    ".local/share/uv",
    "go/bin",
];

/// Devices that compute: they show a command no files, screen or keys.
const DEVICES: [&str; 9] = [
    "/dev/nvidia0",
    "/dev/nvidia1",
    "/dev/nvidia2",
    "/dev/nvidia3",
    "/dev/nvidiactl",
    "/dev/nvidia-uvm",
    "/dev/nvidia-uvm-tools",
    "/dev/kfd",
    "/dev/kvm",
];

/// The caches that commands may write. One that a link replaced leads somewhere else, so it stays
/// closed: a command could have put the link there.
pub(super) fn caches(home: &Path) -> Vec<PathBuf> {
    let Ok(home) = canonical_existing_path(home) else {
        return Vec::new();
    };
    CACHES
        .iter()
        .map(|cache| home.join(cache))
        .filter(|cache| canonical_existing_path(cache).is_ok_and(|real| real == *cache))
        .filter(|cache| cache.is_dir())
        .collect()
}

pub(super) fn home_tools(home: &Path) -> Vec<PathBuf> {
    let home = canonical_existing_path(home).unwrap_or_else(|_| home.to_owned());
    HOME_TOOLS.iter().map(|tool| home.join(tool)).collect()
}

/// The devices of this computer that commands may use. Of `/dev/dri` only the nodes that render:
/// the others can take a picture of the screen.
pub(super) fn devices() -> Vec<PathBuf> {
    let render = std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten();
    let render = render
        .filter(|node| node.file_name().to_string_lossy().starts_with("renderD"))
        .map(|node| node.path());
    let listed = DEVICES.iter().map(PathBuf::from);
    listed.filter(|path| path.exists()).chain(render).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::caches;
    use fl_base::testing::temp_dir;
    use std::fs;

    #[test]
    fn only_real_caches_of_the_home_folder_are_open() {
        let home = temp_dir();
        fs::create_dir_all(home.join(".cargo/registry")).unwrap();
        fs::create_dir_all(home.join(".ssh")).unwrap();
        std::os::unix::fs::symlink(home.join(".ssh"), home.join(".npm")).unwrap();
        let real = fs::canonicalize(&*home).unwrap();
        assert_eq!(caches(&home), [real.join(".cargo/registry")]);
    }
}
