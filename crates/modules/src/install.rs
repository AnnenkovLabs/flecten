//! Putting a module into a project.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::{Error, Result, paths};

use crate::package::{MANIFEST, ModulePackage, create_private, read_module, write_files};

/// Folder of the modules that Flecten installed itself.
pub(crate) fn managed_dir(cwd: &Path) -> PathBuf {
    cwd.join(".flecten").join("modules")
}

/// Copies the module at `source` into the project and gives its new folder.
pub fn install_module(cwd: &Path, source: &Path) -> Result<PathBuf> {
    let module = read_module(&module_source(&paths::resolve_from(cwd, source))?)?;
    let name = &module.manifest.name;
    let target = managed_dir(cwd).join(name);
    let origin = paths::canonical_existing_path(&module.path)?;
    if target.starts_with(&origin) {
        return Err(Error::invalid("Install destination is inside its source"));
    }
    if target.exists() {
        let text = format!("Module \"{name}\" is already installed. Remove it first to reinstall.");
        return Err(Error::invalid(text));
    }
    publish_module(cwd, &module)
}

/// Writes a module into the project. Its folder must not exist yet; nothing stays of a failure.
pub fn publish_module(cwd: &Path, module: &ModulePackage) -> Result<PathBuf> {
    let parent = managed_dir(cwd);
    let target = parent.join(&module.manifest.name);
    fs::create_dir_all(&parent).map_err(|error| Error::file("create", &parent, error))?;
    create_private(&target, false).map_err(|error| Error::file("create", &target, error))?;
    if let Err(error) = write_files(&target, module) {
        let _ = fs::remove_dir_all(&target);
        return Err(error);
    }
    Ok(target)
}

/// The module folder that the user meant: its manifest, the folder of that, or the single folder
/// inside, as archives unpack.
pub(crate) fn module_source(source: &Path) -> Result<PathBuf> {
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|part| part == name);
    let info = source
        .symlink_metadata()
        .map_err(|error| Error::file("read", source, error))?;
    let parent = source.parent().unwrap_or(source);
    if info.is_file() {
        let root = parent
            .parent()
            .filter(|_| named(source, "module.json") && named(parent, ".flecten-module"));
        let missing = "Select a module folder containing .flecten-module/module.json";
        return root
            .map(Path::to_owned)
            .ok_or_else(|| Error::invalid(missing));
    }
    if !info.is_dir() {
        return Err(Error::invalid("Module must be a directory"));
    }
    if source.join(MANIFEST).exists() {
        return Ok(source.to_owned());
    }
    if named(source, ".flecten-module") && source.join("module.json").exists() {
        return Ok(parent.to_owned());
    }
    let mut visible = fl_base::fs::read_dir_sorted(source)?
        .into_iter()
        .filter(|entry| !entry.name.starts_with('.'));
    let nested = match (visible.next(), visible.next()) {
        (Some(only), None) if only.path.join(MANIFEST).exists() => only.path,
        _ => return Ok(source.to_owned()),
    };
    Ok(nested)
}
