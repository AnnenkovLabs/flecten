//! The server's side of a move of Lines. Chunks go to a staging folder; only when every file is
//! there and matches what the computer announced do they replace the server's own `lines/`, so a
//! move that breaks halfway leaves the running lines untouched.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{BoxFuture, Error, Result, task, time};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::tree_digest::{Digest, MIGRATION_ROOTS, tree_digest};

/// What the import does to the running server.
pub(crate) trait ImportHost: Send + Sync {
    /// The server already has lines of its own, or took lines before.
    fn refused(&self) -> Result<bool>;
    fn stop_lines(&self) -> BoxFuture<'static, Result<()>>;
    fn start_lines(&self) -> BoxFuture<'static, Result<()>>;
    fn migrated(&self) -> BoxFuture<'static, Result<()>>;
}

#[derive(Deserialize)]
struct Part {
    path: String,
    content: String,
    #[serde(default)]
    append: Option<bool>,
    /// `content` is the file's bytes, not its text.
    #[serde(default)]
    base64: Option<bool>,
}

/// One chunk of a move.
#[derive(Deserialize)]
pub(crate) struct Import {
    files: Vec<Part>,
    #[serde(default)]
    begin: Option<bool>,
    /// The last chunk names what must have arrived.
    #[serde(default)]
    done: Option<Digest>,
}

impl Import {
    pub(crate) fn parse(command: Value) -> Option<Self> {
        let import: Self = fl_base::json::from_value(command).ok()?;
        let paths = import
            .files
            .iter()
            .all(|file| (1..=1024).contains(&file.path.chars().count()));
        (import.files.len() <= 2000 && paths).then_some(import)
    }
}

/// Where a file of a chunk goes; `None` when it is not a file inside one of the moved folders.
fn target(staging: &Path, path: &str) -> Option<PathBuf> {
    // A computer on Windows writes its paths with backslashes.
    let path = path.replace('\\', "/");
    let inside = MIGRATION_ROOTS.iter().any(|root| {
        path.strip_prefix(root)
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(|rest| !rest.is_empty())
    });
    let plain = Path::new(&path)
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    (inside && plain).then(|| staging.join(path))
}

fn create_private(folder: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

fn write_parts(staging: &Path, parts: Vec<Part>) -> Result<()> {
    for part in parts {
        let target = target(staging, &part.path)
            .ok_or_else(|| Error::invalid(format!("{} is outside lines/.", part.path)))?;
        if let Some(folder) = target.parent() {
            create_private(folder)?;
        }
        let mut options = fs::File::options();
        options.create(true);
        if part.append == Some(true) {
            options.append(true);
        } else {
            options.write(true).truncate(true);
        }
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let bytes = if part.base64 == Some(true) {
            STANDARD
                .decode(&part.content)
                .map_err(|_| Error::invalid(format!("{} is not base64.", part.path)))?
        } else {
            part.content.into_bytes()
        };
        options.open(&target)?.write_all(&bytes)?;
    }
    Ok(())
}

/// Renames a folder that may not exist.
fn rename(from: &Path, to: &Path) -> Result<()> {
    match fs::rename(from, to) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// The date and time as part of a folder name.
pub(crate) fn stamp() -> String {
    time::now_iso()[..19].replace(':', "-")
}

/// Puts the staged folders in place; what the server had stays beside them.
fn publish(profile: &Path, staging: &Path) -> Result<()> {
    let stamp = stamp();
    for root in MIGRATION_ROOTS {
        let target = profile.join(root);
        let mut before = target.clone().into_os_string();
        before.push(format!(".before-import-{stamp}"));
        rename(&target, Path::new(&before))?;
        if let Some(folder) = target.parent() {
            create_private(folder)?;
        }
        rename(&staging.join(root), &target)?;
    }
    Ok(())
}

fn discard(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    task::blocking("lines import", Box::new(work)).await
}

pub(crate) struct LinesImport {
    profile: PathBuf,
    host: Arc<dyn ImportHost>,
    /// Whether a move is under way; held over a whole chunk.
    active: Mutex<bool>,
}

impl LinesImport {
    pub(crate) fn new(profile: PathBuf, host: Arc<dyn ImportHost>) -> Self {
        Self {
            profile,
            host,
            active: Mutex::new(false),
        }
    }

    pub(crate) async fn run(&self, import: Import) -> Result<Value> {
        let mut active = self.active.lock().await;
        let staging = self.profile.join("import-staging");
        if import.begin == Some(true) {
            if self.host.refused()? {
                return Err(Error::invalid("This server already has lines of its own."));
            }
            let folder = staging.clone();
            blocking(move || {
                discard(&folder)?;
                Ok(create_private(&folder)?)
            })
            .await?;
            *active = true;
        }
        if !*active {
            return Err(Error::invalid("Start the move from the first chunk."));
        }
        let mut stopped = false;
        let result = self
            .chunk(&staging, import, &mut active, &mut stopped)
            .await;
        if result.is_err() {
            *active = false;
            let folder = staging.clone();
            let _ = blocking(move || discard(&folder)).await;
            if stopped {
                let _ = self.host.start_lines().await;
            }
        }
        result
    }

    async fn chunk(
        &self,
        staging: &Path,
        import: Import,
        active: &mut bool,
        stopped: &mut bool,
    ) -> Result<Value> {
        let (folder, parts) = (staging.to_owned(), import.files);
        blocking(move || write_parts(&folder, parts)).await?;
        let Some(done) = import.done else {
            return Ok(json!({}));
        };
        let folder = staging.to_owned();
        let arrived = blocking(move || tree_digest(&folder)).await?;
        if arrived != done {
            return Err(Error::invalid(format!(
                "The lines did not arrive intact: {} files sent, {} matched.",
                done.files, arrived.files
            )));
        }
        self.host.stop_lines().await?;
        *stopped = true;
        let (profile, folder) = (self.profile.clone(), staging.to_owned());
        blocking(move || {
            publish(&profile, &folder)?;
            discard(&folder)
        })
        .await?;
        *active = false;
        self.host.migrated().await?;
        self.host.start_lines().await?;
        Ok(json!(arrived))
    }
}
