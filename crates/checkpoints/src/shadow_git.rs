//! A private git repository in `<state>/shadow` that indexes the workspace. It never writes to the
//! user's repository: the user's objects are read through `objects/info/alternates` and the user's
//! index is copied once as a warm stat cache.

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fl_base::git::{GitCall, GitOutput, git_base_environment, run_git};
use fl_base::paths::{canonical_path, resolve, resolve_from};
use fl_base::{Error, Result};
use tokio::time::Instant;

const SHADOW_CONFIG: &str = "[core]
\tautocrlf = false
\tfsmonitor = false
\thooksPath = /dev/null
\tuntrackedCache = true
\tquotePath = false
\tcompression = 0
\tlooseCompression = 0
\tsafecrlf = false
\tsplitIndex = false
[gc]
\tauto = 0
[index]
\tsparse = false
[maintenance]
\tauto = false
";

/// Content goes into the shadow repository byte for byte: no line ending or filter conversion.
const SHADOW_ATTRIBUTES: &str = "* -text -filter -eol -ident -working-tree-encoding -diff\n";

/// One git command in the shadow repository.
#[derive(Default)]
pub(crate) struct Call {
    pub input: Option<Vec<u8>>,
    pub deadline: Option<Instant>,
    pub max_output: Option<usize>,
}

impl Call {
    pub fn until(deadline: Instant) -> Self {
        Self {
            deadline: Some(deadline),
            ..Self::default()
        }
    }
}

pub(crate) struct ShadowGit {
    pub git_dir: PathBuf,
    pub work_tree: PathBuf,
}

fn file_error(path: &Path) -> impl Fn(std::io::Error) -> Error {
    move |error| Error::file("write", path, error)
}

impl ShadowGit {
    pub fn new(work_tree: &Path, git_dir: &Path) -> Self {
        Self {
            work_tree: resolve(work_tree),
            git_dir: resolve(git_dir),
        }
    }

    pub fn index_file(&self) -> PathBuf {
        self.git_dir.join("index")
    }

    pub async fn run(&self, args: &[&str], call: Call) -> Result<GitOutput> {
        self.run_in(&self.work_tree, &self.index_file(), args, call)
            .await
    }

    /// The files of a repository inside the workspace that it does not ignore, relative to it. An
    /// index that does not exist makes git list all of them.
    pub async fn files_inside(&self, folder: &Path, call: Call) -> Result<GitOutput> {
        let args = ["ls-files", "-z", "-o", "--exclude-standard"];
        let index = self.git_dir.join("no-index");
        self.run_in(folder, &index, &args, call).await
    }

    async fn run_in(
        &self,
        work_tree: &Path,
        index: &Path,
        args: &[&str],
        call: Call,
    ) -> Result<GitOutput> {
        let mut env = git_base_environment();
        for (name, value) in [
            ("GIT_DIR", self.git_dir.as_os_str()),
            ("GIT_WORK_TREE", work_tree.as_os_str()),
            ("GIT_INDEX_FILE", index.as_os_str()),
            ("GIT_CONFIG_NOSYSTEM", OsStr::new("1")),
            ("GIT_CONFIG_GLOBAL", OsStr::new("/dev/null")),
            ("GIT_OPTIONAL_LOCKS", OsStr::new("0")),
            ("GIT_TERMINAL_PROMPT", OsStr::new("0")),
            ("GIT_LITERAL_PATHSPECS", OsStr::new("1")),
            // These win over the settings file, which something may rewrite while we run.
            ("GIT_CONFIG_COUNT", OsStr::new("2")),
            ("GIT_CONFIG_KEY_0", OsStr::new("core.fsmonitor")),
            ("GIT_CONFIG_VALUE_0", OsStr::new("false")),
            ("GIT_CONFIG_KEY_1", OsStr::new("core.hooksPath")),
            ("GIT_CONFIG_VALUE_1", OsStr::new("/dev/null")),
        ] {
            env.insert(name.to_owned(), value.to_owned());
        }
        let call = GitCall {
            input: call.input,
            deadline: call.deadline,
            max_output: call.max_output,
        };
        run_git(OsStr::new("git"), args, work_tree, &env, call).await
    }

    /// Creates the repository, or sets up an existing one anew: a folder that came with the project
    /// may name programs in its settings. Its objects stay. False when git is missing or cannot
    /// make it.
    pub async fn ensure(&self, deadline: Instant, sha256: bool) -> Result<bool> {
        if fs::symlink_metadata(&self.git_dir).is_ok_and(|found| found.is_symlink()) {
            fs::remove_file(&self.git_dir).map_err(file_error(&self.git_dir))?;
        }
        // Without `HEAD` git takes the folder for a new one and writes the settings itself.
        for name in ["HEAD", "config", "config.worktree", "commondir"] {
            crate::objects::remove_if_there(&self.git_dir.join(name))?;
        }
        fs::create_dir_all(&self.git_dir).map_err(file_error(&self.git_dir))?;
        // It reads the objects and the index of the user's repository, so it names them as that does.
        let mut args = vec!["init", "--quiet"];
        if sha256 {
            args.push("--object-format=sha256");
        }
        let init = self.run(&args, Call::until(deadline)).await;
        if !init.is_ok_and(|out| out.code == 0) {
            return Ok(false);
        }
        let config = self.git_dir.join("config");
        let mut text = fs::read_to_string(&config).map_err(file_error(&config))?;
        text.push_str(SHADOW_CONFIG);
        fs::write(&config, text).map_err(file_error(&config))?;
        let info = self.git_dir.join("info");
        fs::create_dir_all(&info).map_err(file_error(&info))?;
        fs::write(info.join("attributes"), SHADOW_ATTRIBUTES).map_err(file_error(&info))?;
        let hooks = self.git_dir.join("hooks");
        match fs::remove_dir_all(&hooks) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(file_error(&hooks)(error)),
            _ => Ok(true),
        }
    }

    /// Mirrors what the user's git ignores, so both repositories ignore the same files: the list
    /// of the person, the rules of a repository around the workspace and the exclude file.
    pub fn write_excludes(
        &self,
        person: Option<&Path>,
        user_git_dir: Option<&Path>,
        own: &[&str],
    ) -> Result<()> {
        let read = |path: PathBuf| {
            String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned()
        };
        // Later lines win, as the nearer rules of git do.
        let mut text = person.map(|path| read(path.to_owned())).unwrap_or_default();
        text.push('\n');
        text.push_str(&rules_above(&self.work_tree));
        text.extend(own.iter().map(|line| format!("{line}\n")));
        if let Some(dir) = user_git_dir {
            text.push_str(&read(dir.join("info").join("exclude")));
        }
        let path = self.git_dir.join("info").join("exclude");
        fs::write(&path, text).map_err(file_error(&path))
    }

    pub fn link_objects(&self, user_objects: Option<&Path>) -> Result<()> {
        let info = self.git_dir.join("objects").join("info");
        let file = info.join("alternates");
        let Some(objects) = user_objects else {
            return crate::objects::remove_if_there(&file);
        };
        fs::create_dir_all(&info).map_err(file_error(&info))?;
        fs::write(&file, format!("{}\n", objects.display())).map_err(file_error(&file))
    }

    pub fn seed_index(&self, user_index: &Path) -> Result<()> {
        fs::copy(user_index, self.index_file())
            .map(drop)
            .map_err(file_error(&self.index_file()))
    }

    pub fn clear_lock(&self) -> Result<()> {
        crate::objects::remove_if_there(&self.git_dir.join("index.lock"))
    }
}

/// The ignore rules that a repository around `work_tree` has for it. Git reads none from above the
/// work tree of the shadow repository. A rule without a path holds at any depth; one with a path
/// is kept when it leads into the workspace.
fn rules_above(work_tree: &Path) -> String {
    let Some(top) = work_tree
        .ancestors()
        .find(|folder| folder.join(".git").exists())
    else {
        return String::new();
    };
    // A repository of dot files in the home folder says nothing about the projects below it.
    let home = std::env::var_os("HOME");
    if top == work_tree || home.is_some_and(|home| Path::new(&home) == top) {
        return String::new();
    }
    let mut folders: Vec<&Path> = work_tree
        .ancestors()
        .skip(1)
        .take_while(|folder| folder.starts_with(top))
        .collect();
    folders.reverse();
    let mut rules = String::new();
    for folder in folders {
        let Ok(inside) = work_tree.strip_prefix(folder) else {
            continue;
        };
        let inside = format!("{}/", inside.to_string_lossy().replace('\\', "/"));
        let text = fs::read_to_string(folder.join(".gitignore")).unwrap_or_default();
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let (not, pattern) = match line.strip_prefix('!') {
                Some(pattern) => ("!", pattern),
                None => ("", line),
            };
            if pattern.trim_end_matches('/').contains('/') {
                let from_folder = pattern.strip_prefix('/').unwrap_or(pattern);
                if let Some(rest) = from_folder.strip_prefix(&inside)
                    && !rest.is_empty()
                {
                    rules.push_str(&format!("{not}/{rest}\n"));
                }
            } else {
                rules.push_str(&format!("{line}\n"));
            }
        }
    }
    rules
}

/// The ignore list the person keeps for every repository.
pub(crate) async fn person_excludes(work_tree: &Path, deadline: Instant) -> Option<PathBuf> {
    let call = GitCall {
        deadline: Some(deadline.min(Instant::now() + Duration::from_secs(2))),
        ..GitCall::default()
    };
    let args = ["config", "--global", "--path", "--get", "core.excludesfile"];
    let env = git_base_environment();
    let out = run_git(OsStr::new("git"), &args, work_tree, &env, call)
        .await
        .ok()?;
    let named = out.text().trim().to_owned();
    if out.code == 0 && !named.is_empty() {
        return Some(resolve_from(work_tree, Path::new(&named)));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(config.join("git").join("ignore"))
}

/// Where the user's repository keeps its objects and index.
pub(crate) struct UserRepo {
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    /// Its settings make a copied index unsafe as a byte-exact cache.
    pub converts: bool,
    pub sha256: bool,
}

fn same_root(left: &str, right: &Path) -> bool {
    let (Ok(left), Ok(right)) = (canonical_path(Path::new(left)), canonical_path(right)) else {
        return false;
    };
    if cfg!(windows) {
        left.to_string_lossy().to_lowercase() == right.to_string_lossy().to_lowercase()
    } else {
        left == right
    }
}

pub(crate) async fn find_user_repo(work_tree: &Path, deadline: Instant) -> Option<UserRepo> {
    let each = || GitCall {
        deadline: Some(deadline.min(Instant::now() + Duration::from_secs(2))),
        ..GitCall::default()
    };
    let env = git_base_environment();
    let mut quiet = env.clone();
    quiet.insert("GIT_OPTIONAL_LOCKS".to_owned(), "0".into());
    let git = OsStr::new("git");
    let args = [
        "rev-parse",
        "--path-format=absolute",
        "--show-toplevel",
        "--git-dir",
        "--git-common-dir",
        "--show-object-format",
    ];
    let out = run_git(git, &args, work_tree, &quiet, each()).await.ok()?;
    if out.code != 0 {
        return None;
    }
    let text = out.text();
    let mut lines = text.lines().filter(|line| !line.is_empty());
    let (top, git_dir, common_dir) = (lines.next()?, lines.next()?, lines.next()?);
    let sha256 = lines.next() == Some("sha256");
    if !same_root(top, work_tree) {
        return None;
    }
    let config = ["config", "--list", "--null"];
    let settings = run_git(git, &config, work_tree, &env, each()).await;
    let converts = settings.is_ok_and(|out| out.code == 0 && settings_convert(&out.text()));
    Some(UserRepo {
        git_dir: resolve_from(work_tree, Path::new(git_dir)),
        common_dir: resolve_from(work_tree, Path::new(common_dir)),
        converts,
        sha256,
    })
}

/// Whether `git config --list --null` (`key\nvalue\0`) has settings that rewrite content between
/// the work tree and the index, or change the index format.
fn settings_convert(raw: &str) -> bool {
    raw.split('\0')
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            let (key, value) = entry.split_once('\n').unwrap_or((entry, "true"));
            let key = key.to_lowercase();
            let off = ["false", "0", "no", "off"].contains(&value.to_lowercase().as_str());
            key == "core.attributesfile"
                || (["core.autocrlf", "core.splitindex", "index.sparse"].contains(&key.as_str())
                    && !off)
        })
}

#[cfg(test)]
mod tests {
    use super::settings_convert;

    #[test]
    fn converting_settings_are_noticed() {
        assert!(settings_convert("core.autocrlf\ninput\0"));
        assert!(settings_convert("core.splitindex\0"));
        assert!(settings_convert("core.attributesfile\n/x\0"));
        assert!(!settings_convert("core.autocrlf\nFalse\0user.name\nx\0"));
    }
}
