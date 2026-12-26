//! Where one Twin looks, and the only folder it may write.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::Result;
use fl_base::fs::create_dir_durable;
use fl_base::js::{JsCommand, script_host};
use fl_base::paths::canonical_path;
use fl_browser_vault::installed_browser;
use fl_exec::SandboxKind;
use fl_ports::OsSandbox;

/// The places and limits of one Twin.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TwinWorkspace {
    /// Project folder: the working folder of every command, always read-only.
    pub cwd: PathBuf,
    /// Its own folder: notes, screenshots, the profile of its browser.
    pub desk: PathBuf,
    /// What it may read.
    pub roots: Vec<PathBuf>,
    /// What it may not read, even inside of these.
    pub denied: Vec<PathBuf>,
    pub env: BTreeMap<String, String>,
    /// Absent where the system cannot confine a shell; Twin then has file tools only.
    pub sandbox: Option<Arc<OsSandbox>>,
}

/// What a workspace is made from.
pub(crate) struct WorkspaceOptions {
    pub cwd: PathBuf,
    pub desk: PathBuf,
    /// More readable roots: the library of cases, the session folder, imported histories.
    pub roots: Vec<PathBuf>,
    pub network: bool,
    pub denied: Vec<PathBuf>,
    pub env_allowlist: Vec<String>,
    /// What can confine a shell here.
    pub confinement: SandboxKind,
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A macOS app needs its whole bundle to start, any other browser the folder it is in.
fn browser_root(browser: &Path) -> Result<Option<PathBuf>> {
    let real = canonical_path(browser)?;
    let is_bundle = |folder: &&Path| folder.extension().is_some_and(|name| name == "app");
    let bundle = real.ancestors().filter(is_bundle).last();
    Ok(bundle.or_else(|| real.parent()).map(Path::to_owned))
}

/// The command that runs a script, by a path without links, and the folders it needs. Nothing when
/// the helper is not there: Twin can still look without scripts.
fn script_command() -> Option<(String, Vec<PathBuf>)> {
    let JsCommand { program, args } = script_host().ok()?;
    let program = canonical_path(&program).ok()?;
    let files = args.iter().map(Path::new).filter(|path| path.is_absolute());
    let folders = [program.as_path()].into_iter().chain(files);
    let folders = folders
        .filter_map(Path::parent)
        .map(Path::to_owned)
        .collect();
    let command: Vec<String> = [text(&program)].into_iter().chain(args.clone()).collect();
    Some((command.join(" "), folders))
}

impl TwinWorkspace {
    /// Makes the desk and finds the browser and the script runner.
    pub fn open(options: WorkspaceOptions) -> Result<Self> {
        create_dir_durable(&options.desk, Some(0o700))?;
        let cwd = canonical_path(&options.cwd)?;
        let desk = canonical_path(&options.desk)?;
        let mut roots = vec![cwd.clone()];
        for root in &options.roots {
            let root = canonical_path(root)?;
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        let mut env = BTreeMap::from([("TWIN_DESK".to_owned(), text(&desk))]);
        let mut read_only_paths = roots.clone();
        if let Some((command, folders)) = script_command() {
            env.insert("TWIN_SCRIPT".to_owned(), command);
            read_only_paths.extend(folders);
        }
        if let Some(browser) = options.network.then(installed_browser).flatten() {
            read_only_paths.extend(browser_root(&browser)?);
            env.insert("TWIN_BROWSER".to_owned(), text(&browser));
        }
        let sandbox = (options.confinement != SandboxKind::None).then(|| {
            Arc::new(OsSandbox {
                enabled: true,
                isolated: true,
                allow_network: options.network,
                workspace_root: desk.clone(),
                env_allowlist: options.env_allowlist,
                read_only_paths,
                read_denied_paths: options.denied.clone(),
                ..OsSandbox::default()
            })
        });
        Ok(Self {
            cwd,
            desk,
            roots,
            denied: options.denied,
            env,
            sandbox,
        })
    }

    /// The temporary folder of its commands.
    pub fn scratch(&self) -> PathBuf {
        self.desk.join("tmp")
    }

    /// Whether a page can be opened: that takes a shell.
    pub fn has_browser(&self) -> bool {
        self.sandbox.is_some() && self.env.contains_key("TWIN_BROWSER")
    }
}
