//! A throwaway bare repository for everything the runtime writes with git.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::git::{GitCall, GitEnvironment, git_base_environment, run_git};
use fl_base::{Error, Result, hash};

use crate::hub::Hub;
use crate::schemas::Pull;

const TIMEOUT: Duration = Duration::from_secs(120);
const MAX_OUTPUT: usize = 32 * 1024 * 1024;

pub(crate) struct GitOut {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

/// What git said, short enough for a message.
pub(crate) fn failure(what: &str, out: &GitOut) -> Error {
    let said = out.stderr.trim();
    if said.is_empty() {
        return Error::invalid(format!("{what}."));
    }
    let lines: Vec<_> = said.split('\n').collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" ");
    Error::invalid(format!("{what}: {tail}"))
}

/// Variables of one git call beyond the base ones.
pub(crate) type Env = Vec<(&'static str, OsString)>;

/// Credentials travel in the environment of the one git process, never in a URL or an argument.
fn authorization(token: &str) -> Env {
    let basic = STANDARD.encode(format!("x-access-token:{token}"));
    vec![
        ("GIT_CONFIG_COUNT", "1".into()),
        ("GIT_CONFIG_KEY_0", "http.extraHeader".into()),
        (
            "GIT_CONFIG_VALUE_0",
            format!("Authorization: Basic {basic}").into(),
        ),
    ]
}

/// Objects of the person's repository are read through `alternates`; every object, index and ref the
/// runtime writes lands here, so the person's checkout, branches, index and hooks are never touched.
pub(crate) struct Scratch {
    pub dir: PathBuf,
    root: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Left in the temporary folder when it cannot be removed.
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

async fn exec(args: &[&str], cwd: &Path, extra: Env) -> Result<GitOut> {
    let mut environment: GitEnvironment = git_base_environment();
    let fixed = [
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ];
    for (name, value) in fixed {
        environment.insert(name.to_owned(), value.into());
    }
    for (name, value) in extra {
        environment.insert(name.to_owned(), value);
    }
    let call = GitCall {
        deadline: Some(tokio::time::Instant::now() + TIMEOUT),
        max_output: Some(MAX_OUTPUT),
        ..GitCall::default()
    };
    let out = run_git(OsStr::new("git"), args, cwd, &environment, call).await?;
    Ok(GitOut {
        ok: out.code == 0 && !out.timed_out && !out.truncated,
        stdout: out.text(),
        stderr: out.stderr,
    })
}

impl Scratch {
    pub async fn open(alternates: Option<&Path>) -> Result<Self> {
        let root = std::env::temp_dir().join(format!("flecten-github-{}", hash::uuid()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&root)?;
        let scratch = Self {
            dir: root.join("repo.git"),
            root,
        };
        let dir = scratch.dir.to_string_lossy().into_owned();
        // An empty template keeps hooks from the person's git setup out of this repository.
        let made = exec(
            &["init", "--bare", "--template=", &dir],
            &scratch.root,
            Vec::new(),
        )
        .await?;
        if !made.ok {
            return Err(failure("Could not prepare a temporary repository", &made));
        }
        if let Some(common) = alternates {
            let info = scratch.dir.join("objects").join("info");
            std::fs::create_dir_all(&info)?;
            let objects = common.join("objects");
            std::fs::write(info.join("alternates"), format!("{}\n", objects.display()))?;
        }
        Ok(scratch)
    }

    /// Runs git against this repository.
    pub async fn run(&self, args: &[&str]) -> Result<GitOut> {
        self.run_in(args, Vec::new(), &self.dir).await
    }

    /// The same from `cwd`, for a command that needs a work tree.
    pub async fn run_in(&self, args: &[&str], mut env: Env, cwd: &Path) -> Result<GitOut> {
        env.push(("GIT_DIR", self.dir.clone().into()));
        exec(args, cwd, env).await
    }

    pub async fn fetch(&self, url: &str, token: &str, refspec: &str) -> Result<GitOut> {
        let args = ["fetch", "--no-tags", url, refspec];
        self.run_in(&args, authorization(token), &self.dir).await
    }

    pub async fn push(&self, url: &str, token: &str, refspec: &str) -> Result<GitOut> {
        let args = ["push", url, refspec];
        self.run_in(&args, authorization(token), &self.dir).await
    }

    /// Copies the objects behind `name` into another repository. No ref, index, checkout or hook of
    /// it is touched.
    pub async fn export(&self, git_dir: &Path, name: &str) -> Result<GitOut> {
        let from = self.dir.to_string_lossy().into_owned();
        let args = [
            "fetch",
            "--no-write-fetch-head",
            "--no-auto-gc",
            "--no-tags",
            &from,
            name,
        ];
        let env = vec![("GIT_DIR", git_dir.as_os_str().to_owned())];
        exec(&args, &self.root, env).await
    }
}

impl Hub {
    /// The author and committer of every commit the runtime makes: the App's bot account.
    pub(crate) fn bot_identity(&self) -> Result<Env> {
        let data = self.app.store.data();
        let bot = data
            .app
            .as_ref()
            .ok_or_else(|| Error::invalid("GitHub is not connected."))?;
        let email = format!("{}+{}@users.noreply.github.com", bot.id, bot.bot_login);
        Ok(vec![
            ("GIT_AUTHOR_NAME", bot.bot_login.clone().into()),
            ("GIT_AUTHOR_EMAIL", email.clone().into()),
            ("GIT_COMMITTER_NAME", bot.bot_login.clone().into()),
            ("GIT_COMMITTER_EMAIL", email.into()),
        ])
    }

    /// The files a trial merge of the pull request's head into its base would conflict on.
    pub(crate) async fn conflict_files(&self, repo: &str, pull: &Pull) -> Result<Vec<String>> {
        let token = self.app.repo_token(repo, None).await?;
        let url = self.git_url(repo);
        let scratch = Scratch::open(None).await?;
        let head = format!("+refs/heads/{}:refs/heads/head", pull.head.name);
        let base = format!("+refs/heads/{}:refs/heads/base", pull.base.name);
        if !scratch.fetch(&url, &token, &head).await?.ok
            || !scratch.fetch(&url, &token, &base).await?.ok
        {
            return Ok(Vec::new());
        }
        let args = [
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "base",
            "head",
        ];
        let merged = scratch.run(&args).await?;
        Ok(conflict_names(&merged.stdout))
    }
}

/// The first line is a tree, then the conflicted names, then a blank line.
pub(crate) fn conflict_names(output: &str) -> Vec<String> {
    let block = output.split("\n\n").next().unwrap_or_default();
    let names = block.split('\n').skip(1).filter(|name| !name.is_empty());
    names.map(str::to_owned).collect()
}
