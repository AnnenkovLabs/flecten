//! Putting a module into a project.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::{Error, Result, hash, paths};

use crate::package::{
    MANIFEST, ModulePackage, create_private, read_module, runtime_dir, write_files,
};

/// Folder of the modules that Flecten installed itself.
pub(crate) fn managed_dir(cwd: &Path) -> PathBuf {
    cwd.join(".flecten").join("modules")
}

/// Folder of the last removed or replaced copy of each module: a person may have changed files
/// there that exist nowhere else.
fn removed_dir(cwd: &Path) -> PathBuf {
    cwd.join(".flecten").join("modules-removed")
}

/// A module that was written into the project.
#[derive(Debug)]
pub struct Published {
    pub folder: PathBuf,
    /// Where the version it replaced waits.
    replaced: Option<PathBuf>,
}

impl Published {
    /// Puts the project back as it was.
    pub(crate) fn undo(&self) {
        let _ = fs::remove_dir_all(&self.folder);
        if let Some(replaced) = &self.replaced {
            let _ = fs::rename(replaced, &self.folder);
        }
    }
}

/// Moves the folder of an installed module out of the way and gives its new place.
pub(crate) fn set_aside(cwd: &Path, folder: &Path) -> Result<PathBuf> {
    let failed = |error| Error::file("move", folder, error);
    let parent = removed_dir(cwd);
    fs::create_dir_all(&parent).map_err(failed)?;
    let aside = parent.join(folder.file_name().unwrap_or_default());
    if aside.symlink_metadata().is_ok() {
        fs::remove_dir_all(&aside).map_err(failed)?;
    }
    fs::rename(folder, &aside).map_err(failed)?;
    Ok(aside)
}

/// Copies the module at `source` into the project, in place of the version that is there.
pub fn install_module(cwd: &Path, source: &Path) -> Result<Published> {
    let module = read_module(&module_source(&paths::resolve_from(cwd, source))?)?;
    let target = managed_dir(cwd).join(&module.manifest.name);
    let origin = paths::canonical_existing_path(&module.path)?;
    if target.starts_with(&origin) {
        return Err(Error::invalid("Install destination is inside its source"));
    }
    publish_module(cwd, &module)
}

/// Writes a module into the project. It appears there whole and only then takes the place of an
/// older version, so a failure leaves the project as it was.
pub(crate) fn publish_module(cwd: &Path, module: &ModulePackage) -> Result<Published> {
    let parent = managed_dir(cwd);
    let target = parent.join(&module.manifest.name);
    fs::create_dir_all(&parent).map_err(|error| Error::file("create", &parent, error))?;
    let staging = runtime_dir(cwd)?.join(format!("install-{}", hash::uuid()));
    create_private(&staging, false).map_err(|error| Error::file("create", &staging, error))?;
    let written = write_files(&staging, module).and_then(|()| {
        let is_there = target.symlink_metadata().is_ok();
        is_there.then(|| set_aside(cwd, &target)).transpose()
    });
    let moved = written.and_then(|replaced| {
        let published = Published {
            folder: target.clone(),
            replaced,
        };
        match fs::rename(&staging, &target) {
            Ok(()) => Ok(published),
            Err(error) => {
                published.undo();
                Err(Error::file("create", &target, error))
            }
        }
    });
    if moved.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    moved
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
