//! A copy of the agent and the UI in the profile: the mount of an AppImage is gone when the app
//! closes, so a service cannot start from it.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::{Abort, Result};

fn copy_tree(from: &Path, to: &Path, signal: &Abort) -> Result<()> {
    signal.check()?;
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()), signal)?;
        }
    } else if meta.is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(from)?, to)?;
    } else {
        fs::copy(from, to)?;
    }
    Ok(())
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Publishes `<profile>/runtime` from the running agent. Blocking.
pub(crate) fn copy_runtime(
    profile: &Path,
    agent: &Path,
    ui_dir: Option<PathBuf>,
    version: &str,
    signal: &Abort,
) -> Result<()> {
    let runtime = profile.join("runtime");
    let ui = runtime.join("ui");
    let beside = agent.parent().unwrap_or(Path::new("."));
    let source = ui_dir.unwrap_or_else(|| beside.join("app.asar.unpacked/ui/dist"));
    signal.check()?;
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(&runtime)?;
    // The core looks for its JavaScript helper beside itself.
    let helper = beside.join("flecten-js");
    for (from, name) in [
        (helper.as_path(), "flecten-js.tmp"),
        (agent, "flecten-agent.tmp"),
    ] {
        let staged = runtime.join(name);
        fs::copy(from, &staged)?;
        #[cfg(unix)]
        fs::set_permissions(&staged, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    }
    // The source a line reads goes with the agent; it is looked for beside the binary.
    let tree = beside.join("source");
    remove(&runtime.join("source"))?;
    if tree.exists() {
        copy_tree(&tree, &runtime.join("source"), signal)?;
    }
    let staged_ui = runtime.join("ui.tmp");
    remove(&staged_ui)?;
    copy_tree(&source, &staged_ui, signal)?;
    signal.check()?;

    // Linux cannot rename over a populated directory. Publish the staged tree via one link swap.
    let previous = fs::read_link(&ui)
        .ok()
        .and_then(|to| to.to_str().map(str::to_owned));
    let next = if previous.as_deref() == Some("ui.a") {
        "ui.b"
    } else {
        "ui.a"
    };
    remove(&runtime.join(next))?;
    fs::rename(&staged_ui, runtime.join(next))?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(next, &staged_ui)?;
    fs::rename(&staged_ui, &ui)?;
    for name in ["flecten-js", "flecten-agent"] {
        fs::rename(runtime.join(format!("{name}.tmp")), runtime.join(name))?;
    }
    fs::write(runtime.join("version.tmp"), version)?;
    fs::rename(runtime.join("version.tmp"), runtime.join("version"))?;
    if let Some(previous) = previous.filter(|name| name == "ui.a" || name == "ui.b") {
        remove(&runtime.join(previous))?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_service_gets_the_helper_and_the_interface_with_the_agent_and_an_update_replaces_them() {
        let folder = fl_base::testing::temp_dir();
        let (mount, profile) = (folder.join("mount"), folder.join("profile"));
        fs::create_dir_all(mount.join("ui")).unwrap();
        for version in ["1", "2", "3"] {
            for name in ["flecten-agent", "flecten-js", "ui/index.html"] {
                fs::write(mount.join(name), format!("{name} {version}")).unwrap();
            }
            let ui = Some(mount.join("ui"));
            let agent = mount.join("flecten-agent");
            copy_runtime(&profile, &agent, ui, version, &Abort::new()).unwrap();
            for name in ["flecten-agent", "flecten-js", "ui/index.html"] {
                let copied = fs::read_to_string(profile.join("runtime").join(name)).unwrap();
                assert_eq!(copied, format!("{name} {version}"));
            }
        }
    }
}
