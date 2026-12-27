//! Publishing a branch and catching up with it.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{Error, Result};

use super::{
    Binary, LineSink, RunOptions, SandboxBranch, SelectedRemote, branch_name, git_error, must_git,
    run,
};

/// Longest a push or an update may take.
pub const PUSH_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Git replaces an ignored file without a word when the other commit has one of that name, such as a
/// local `.env`. With this it stops and names the file.
pub(super) const KEEP_IGNORED: &str = "--no-overwrite-ignore";

/// A branch name that is free here and on the remote.
pub(super) async fn new_branch_name(
    cwd: &Path,
    message: &str,
    remote: Option<&str>,
    options: &RunOptions,
) -> Result<String> {
    let refs = [
        "for-each-ref",
        "--format=%(refname)",
        "refs/heads",
        "refs/remotes",
    ];
    let live = async {
        let args = ["ls-remote", "--heads", "--", remote?];
        let options = options.clone().timeout(Duration::from_secs(10));
        Some(run(Binary::Git, cwd, &args, &options).await)
    };
    let (refs, live) = tokio::join!(must_git(cwd, &refs, options), live);
    let refs = refs?;
    let mut existing = HashSet::new();
    for reference in refs.split('\n') {
        if let Some(name) = reference.strip_prefix("refs/heads/") {
            existing.insert(name.to_owned());
        } else if let Some(tracked) = reference.strip_prefix("refs/remotes/") {
            let name = tracked.split_once('/').map_or(tracked, |(_, name)| name);
            existing.insert(name.to_owned());
        }
    }
    if let Some(live) = live.filter(|live| live.ok) {
        let heads = live
            .stdout
            .split('\n')
            .filter_map(|line| line.split('\t').nth(1));
        let names = heads.filter_map(|head| head.strip_prefix("refs/heads/"));
        existing.extend(names.map(str::to_owned));
    }
    Ok(branch_name(message, &existing))
}

fn rejected(stdout: &str) -> bool {
    stdout.split('\n').any(|line| {
        let mut fields = line.split('\t');
        fields.next() == Some("!")
            && matches!(
                fields.nth(1),
                Some("[rejected] (non-fast-forward)" | "[rejected] (fetch first)")
            )
    })
}

pub(super) struct Push<'a> {
    pub cwd: &'a Path,
    pub branch: String,
    pub tracking: SelectedRemote,
    /// Subject of the commit that was just made.
    pub subject: Option<&'a str>,
    pub sandbox: Option<&'a SandboxBranch>,
    pub options: &'a RunOptions,
    pub on_line: LineSink,
}

/// Pushes the branch and returns its name, which the first push of a sandbox branch changes.
pub(super) async fn push(input: Push<'_>, done: &mut Vec<String>) -> Result<String> {
    let Push {
        cwd,
        mut branch,
        tracking,
        subject,
        sandbox,
        options,
        on_line,
    } = input;
    // A branch cut from origin/develop tracks develop; its own commits belong on a branch of its
    // own name. A branch that follows a local one must not move it. The branch of a pull request
    // can have another name here, which `pushRemote` or `push.default` then says.
    let own = format!("refs/heads/{branch}");
    let key = format!("branch.{branch}.pushRemote");
    let push_remote = run(Binary::Git, cwd, &["config", "--get", &key], options).await;
    let every = ["config", "--get", "remote.pushDefault"];
    let push_default = run(Binary::Git, cwd, &every, options).await;
    // Where the person has said pushes go, which is a fork as often as not.
    let said = [&push_remote, &push_default]
        .into_iter()
        .find(|found| found.ok)
        .map(|found| found.stdout.trim().to_owned());
    let default = run(
        Binary::Git,
        cwd,
        &["config", "--get", "push.default"],
        options,
    )
    .await;
    let follows = push_remote.ok || matches!(default.stdout.trim(), "upstream" | "tracking");
    // Then the branch goes on tracking what it did.
    let elsewhere = said.as_ref().is_some_and(|said| {
        let tracked = tracking.upstream.as_ref();
        tracked.is_some_and(|upstream| upstream.remote != *said)
    });
    let upstream = tracking.upstream.filter(|upstream| {
        !elsewhere && upstream.remote != "." && (upstream.merge == own || follows)
    });
    let target = upstream.as_ref().map(|upstream| upstream.remote.clone());
    let Some(target) = said.or(target).or_else(|| tracking.remote.clone()) else {
        return Err(Error::invalid("There is no remote to push to."));
    };
    if let Some(sandbox) = sandbox
        && upstream.is_none()
        && branch == format!("flecten/{}", sandbox.id)
    {
        let subject = match subject {
            Some(subject) => subject.to_owned(),
            None => must_git(cwd, &["log", "-1", "--format=%s", "HEAD"], options).await?,
        };
        let renamed = new_branch_name(cwd, &subject, tracking.remote.as_deref(), options).await?;
        must_git(cwd, &["branch", "-m", &renamed], options).await?;
        branch = renamed;
        done.push(format!("Renamed branch to {}.", redact(&branch)));
        (sandbox.rename)(branch.clone()).await?;
    }
    let merge = upstream.as_ref().map_or_else(
        || format!("refs/heads/{branch}"),
        |upstream| upstream.merge.clone(),
    );
    let refspec = format!("HEAD:{merge}");
    let mut args = vec!["push", "--porcelain"];
    if upstream.is_none() && !elsewhere {
        args.push("-u");
    }
    args.extend(["--", &target, &refspec]);
    let options = RunOptions {
        on_line: Some(on_line),
        ..options.clone().timeout(PUSH_TIMEOUT)
    };
    let result = run(Binary::Git, cwd, &args, &options).await;
    if !result.ok {
        if rejected(&result.stdout) {
            return Err(Error::invalid(
                "The remote branch has newer commits. Update first, then push.",
            ));
        }
        return Err(git_error(&result));
    }
    done.push(format!("Pushed {}.", redact(&branch)));
    Ok(branch)
}

/// Fetches and fast-forwards to the upstream branch.
pub(super) async fn update(cwd: &Path, remote: &str, options: &RunOptions) -> Result<()> {
    let options = options.clone().timeout(PUSH_TIMEOUT);
    must_git(cwd, &["fetch", "--prune", "--", remote], &options).await?;
    let ancestor = async |from: &str, to: &str| {
        run(
            Binary::Git,
            cwd,
            &["merge-base", "--is-ancestor", from, to],
            &options,
        )
        .await
        .code
    };
    if ancestor("HEAD", "@{upstream}").await == 1 && ancestor("@{upstream}", "HEAD").await == 1 {
        return Err(Error::invalid(
            "Your branch and the remote have both moved. Ask Flecten to combine them.",
        ));
    }
    must_git(
        cwd,
        &["merge", KEEP_IGNORED, "--ff-only", "@{upstream}"],
        &options,
    )
    .await?;
    Ok(())
}
