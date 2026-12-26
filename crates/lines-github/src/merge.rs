//! The runtime's half of a merge conflict on a pull request of this repository.

use crate::trial::{marker_lines, trial};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use fl_atlas::lines::{Delegate, render};
use fl_base::{Error, Result, prompt, utf16};
use fl_lines::{FinishedSandbox, Line};

use crate::git::{Scratch, failure};
use crate::hub::Hub;
use crate::owner::git_value;
use crate::schemas::Pull;
use crate::store::MergeRecord;

/// What became of a conflicted pull request.
pub(crate) enum Started {
    /// The two merged after all and the merge was pushed.
    Clean { sha: String },
    /// A task resolves the markers in a sandbox.
    Task {
        files: Vec<String>,
        unsettled: Vec<String>,
        sandbox_id: String,
    },
}

fn bullets(rows: &[String]) -> String {
    let rows: Vec<_> = rows.iter().map(|row| format!("- {row}")).collect();
    rows.join("\n")
}

const PARENTS: [&str; 2] = ["refs/heads/remote", "refs/heads/base"];

/// A sandbox's resolved commit and the merge it resolves.
pub(crate) struct Resolution<'a> {
    pub sandbox: &'a FinishedSandbox,
    pub merge: &'a MergeRecord,
    pub resolved: &'a str,
    pub token: &'a str,
    pub url: &'a str,
}

impl Hub {
    pub(crate) async fn commit_tree(
        &self,
        scratch: &Scratch,
        tree: &str,
        parents: &[&str],
        message: &str,
    ) -> Result<String> {
        let mut args = vec!["commit-tree", tree];
        for parent in parents {
            args.extend(["-p", *parent]);
        }
        args.extend(["-m", message]);
        let out = scratch
            .run_in(&args, self.bot_identity()?, &scratch.dir)
            .await?;
        if !out.ok {
            return Err(failure("Could not make the commit", &out));
        }
        Ok(out.stdout.trim().to_owned())
    }

    /// It merges the base into the head in a throwaway repository. A clean merge is pushed at once.
    /// Otherwise the merge, markers included, becomes the starting commit of a task's sandbox, so the
    /// task only edits files. Nothing for a pull request from a fork.
    pub(crate) async fn start_merge(
        &self,
        line: &Arc<Line>,
        project: &str,
        repo: &str,
        pull: &Pull,
    ) -> Result<Option<Started>> {
        if !pull.head.in_repo(repo) {
            return Ok(None);
        }
        let token = self.app.repo_token(repo, Some(&line.signal)).await?;
        let url = self.git_url(repo);
        let scratch = Scratch::open(None).await?;
        let (head, base) = (&pull.head.name, &pull.base.name);
        for (name, branch) in [("remote", head), ("base", base)] {
            let refspec = format!("+refs/heads/{branch}:refs/heads/{name}");
            let out = scratch.fetch(&url, &token, &refspec).await?;
            if !out.ok {
                return Err(failure(&format!("Could not read {branch}"), &out));
            }
        }
        let merged = trial(&scratch, "refs/heads/base", "refs/heads/remote", None).await?;
        let message = format!("Merge {base} into {head}");
        let sha = self
            .commit_tree(&scratch, &merged.tree, &PARENTS, &message)
            .await?;
        if merged.clean {
            let refspec = format!("{sha}:refs/heads/{head}");
            let pushed = scratch.push(&url, &token, &refspec).await?;
            if !pushed.ok {
                return Err(failure("GitHub did not take the push", &pushed));
            }
            return Ok(Some(Started::Clean { sha }));
        }
        scratch
            .run(&["update-ref", "refs/heads/merge", &sha])
            .await?;
        let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        let common = git_value(Path::new(project), &args)
            .await
            .ok_or_else(|| Error::invalid("The project is not a git repository."))?;
        let exported = scratch
            .export(Path::new(&common), "refs/heads/merge")
            .await?;
        if !exported.ok {
            return Err(failure("Could not prepare the merge", &exported));
        }
        let title = format!("Resolve the merge conflict of {repo}#{}", pull.number);
        let number = pull.number.to_string();
        let unsettled = match merged.unsettled.is_empty() {
            true => "None.".to_owned(),
            false => bullets(&merged.unsettled),
        };
        let files = bullets(&merged.files);
        let brief = render(
            &prompt!("lines/github-conflict-task.md"),
            &[
                ("base", base),
                ("head", head),
                ("repo", repo),
                ("number", &number),
                ("files", &files),
                ("unsettled", &unsettled),
            ],
        );
        let task = Delegate {
            project: project.to_owned(),
            title: utf16::head(&title, 140).to_owned(),
            brief,
            attach: None,
            sandbox: true,
            mode: None,
        };
        let task = line.tasks.delegate(task, &line.signal, Some(&sha)).await?;
        let sandbox_id = task
            .sandbox_id
            .ok_or_else(|| Error::invalid("The merge task has no sandbox."))?;
        let record = MergeRecord {
            repo: repo.to_owned(),
            number: pull.number,
            branch: head.clone(),
            base: base.clone(),
            files: merged.files.clone(),
            unsettled: merged.unsettled.clone(),
        };
        self.app
            .store
            .data()
            .merges
            .insert(sandbox_id.clone(), record);
        self.app.store.save().await?;
        Ok(Some(Started::Task {
            files: merged.files,
            unsettled: merged.unsettled,
            sandbox_id,
        }))
    }

    /// The sandbox's resolution as a merge commit of the branch's current tip and the base's current
    /// tip. The merge is computed again from those tips, so a branch that moved meanwhile still gets
    /// the resolution when it applies. Markers left in a file that held them refuse the whole push.
    pub(crate) async fn resolution(
        &self,
        scratch: &Scratch,
        input: Resolution<'_>,
    ) -> Result<String> {
        let Resolution {
            sandbox,
            merge,
            resolved,
            ..
        } = input;
        let refspec = format!("+refs/heads/{}:refs/heads/base", merge.base);
        let fetched = scratch.fetch(input.url, input.token, &refspec).await?;
        if !fetched.ok {
            return Err(failure(&format!("Could not read {}", merge.base), &fetched));
        }
        let again = trial(scratch, "refs/heads/base", "refs/heads/remote", None).await?;
        let current = self
            .commit_tree(scratch, &again.tree, &PARENTS, "merge")
            .await?;
        let result = trial(scratch, &current, resolved, Some(&sandbox.base)).await?;
        if !result.clean {
            let names = [result.files, result.unsettled].concat().join(", ");
            let names = if names.is_empty() {
                "some files"
            } else {
                &names
            };
            return Err(Error::invalid(format!(
                "The branch moved and the resolution conflicts in {names}."
            )));
        }
        for file in &merge.files {
            let before = format!("{}:{file}", sandbox.base);
            let before = scratch.run(&["cat-file", "-p", &before]).await?.stdout;
            let after = format!("{}:{file}", result.tree);
            let after = scratch.run(&["cat-file", "-p", &after]).await?.stdout;
            let left: HashSet<_> = marker_lines(&before).collect();
            if marker_lines(&after).any(|line| left.contains(line)) {
                return Err(Error::invalid(format!(
                    "{file} still has conflict markers. Resolve them first."
                )));
            }
        }
        let message = format!("Merge {} into {}", merge.base, merge.branch);
        self.commit_tree(scratch, &result.tree, &PARENTS, &message)
            .await
    }
}
