//! Which commands destroy something, and where.

use std::path::{Path, PathBuf};

use fl_base::testing::temp_dir;
use fl_policy::{TargetVerdict, classify_targets, find_destructive};

fn ids(line: &str) -> Vec<String> {
    find_destructive(line)
        .iter()
        .map(|found| found.rule.id.clone())
        .collect()
}

fn verdicts(line: &str, rule: &str, cwd: &Path, root: &Path) -> Vec<TargetVerdict> {
    let found = find_destructive(line);
    let found = found.iter().filter(|found| found.rule.id == rule);
    found
        .flat_map(|found| classify_targets(found, cwd, root))
        .collect()
}

fn native(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
}

fn inside(path: &str, glob: bool) -> TargetVerdict {
    TargetVerdict::Inside {
        path: native(path),
        glob,
    }
}

fn outside(path: impl Into<PathBuf>) -> TargetVerdict {
    TargetVerdict::Outside { path: path.into() }
}

#[test]
fn reads_the_words_not_the_text() {
    assert_eq!(ids("rm build.log"), ["rm-files"]);
    assert_eq!(ids("rm -rf build"), ["rm-files", "rm-recursive"]);
    assert_eq!(ids("rm -r -f build"), ["rm-files", "rm-recursive"]);
    for line in [
        r#"echo "rm -rf /""#,
        "grep -r 'git reset --hard' docs",
        "git reset --soft HEAD~1",
        "git push origin main",
        "git push -- origin main",
        "gh pr view 42",
        "docker run --rm image",
        "docker exec box rm x",
        "npm run publish",
        "find . -name '*.log'",
        "echo x > /dev/null 2> /dev/stderr",
    ] {
        assert_eq!(ids(line), [""; 0], "{line}");
    }
}

#[test]
fn finds_operations_by_subcommand_and_option() {
    for (line, id) in [
        ("git reset --hard HEAD~1", "git-reset-hard"),
        ("git push --force origin main", "git-push-force"),
        ("git stash drop", "git-stash-drop"),
        ("gh pr merge 42 --squash", "gh-pr-merge"),
        ("terraform destroy -auto-approve", "terraform-destroy"),
        ("npm publish", "npm-publish"),
        ("mkfs.ext4 /dev/sda1", "disk-mkfs.ext4"),
        ("cat image > /dev/sda", "device-write"),
        ("cat image > /dev/../dev/sda", "device-write"),
        ("find . -name '*.log' -delete", "find-delete"),
        ("crontab -r", "crontab-remove"),
        // Other spellings of the same operations.
        ("git push origin +main", "git-push-force"),
        ("git push origin :main", "git-push-force"),
        ("git push --prune origin", "git-push-force"),
        ("git push --forc origin main", "git-push-force"),
        ("git branch -d -f old", "git-branch-delete"),
        ("git --namespace x reset --hard", "git-reset-hard"),
        ("git --work-tree x reset --hard", "git-reset-hard"),
        ("docker --context x rm box", "docker-rm"),
        ("docker container rm box", "docker-container-rm"),
        ("podman image rm box", "podman-image-rm"),
        ("helm delete release", "helm-delete"),
        ("kubectl -n prod delete pod x", "kubectl-delete"),
        ("aws --profile prod s3 rm s3://x", "aws-s3-rm"),
        ("cargo +nightly publish", "cargo-publish"),
    ] {
        assert!(
            ids(line).iter().any(|found| found == id),
            "{line}: {:?}",
            ids(line)
        );
    }
}

#[test]
fn looks_through_everything_that_runs_another_program() {
    for line in [
        r#"sh -c "rm -rf dist""#,
        r#"bash -ec "rm -rf dist""#,
        r#"bash -o pipefail -c "rm -rf dist""#,
        r#"sudo sh -c "rm -rf dist""#,
        "echo $(rm -rf dist)",
        "echo $(( $(rm -rf dist) ))",
        "echo $(( '`rm -rf dist`' ))",
        "echo ${x:-<(rm -rf dist)}",
        "sudo -u root rm -rf dist",
        "env -u A B=1 rm -rf dist",
        "env -S 'rm -rf' dist",
        "nice -n 5 rm -rf dist",
        "timeout -k 5 10 rm -rf dist",
        "time -p rm -rf dist",
        "stdbuf -o L rm -rf dist",
        "xargs -n 1 rm -rf",
        "command rm -rf dist",
        "eval 'rm -rf dist'",
        "bash <<< 'rm -rf dist'",
        "bash <<END\nrm -rf dist\nEND",
        "find . -exec rm -rf {} +",
        "find . -exec sh -c 'rm -rf dist' \\;",
        "coproc rm -rf dist",
        "busybox rm -rf dist",
    ] {
        assert!(
            ids(line).iter().any(|id| id == "rm-recursive"),
            "{line}: {:?}",
            ids(line)
        );
    }
}

#[test]
fn judges_targets_against_the_workspace() {
    let dir = temp_dir();
    let root = dir.join("repo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    let judge = |line: &str| verdicts(line, "rm-recursive", &root, &root);
    let git_dir = |path: &str| TargetVerdict::GitDir { path: native(path) };
    let unknown = |word: &str| TargetVerdict::Unknown { word: word.into() };
    assert_eq!(judge("rm -rf build"), [inside("build", false)]);
    assert_eq!(judge("rm -rf ../other"), [outside(dir.join("other"))]);
    let top = root.ancestors().last().unwrap();
    assert_eq!(judge("rm -rf /"), [outside(top)]);
    // Windows has more than one root, and Git Bash writes a drive as a folder.
    for place in ["/etc/hosts", "/c/Users/a"] {
        let line = format!("rm -rf {place}");
        assert_eq!(judge(&line), [outside(top.join(&place[1..]))]);
        assert_eq!(judge(&format!("cd {place}; rm -rf {place}")), judge(&line));
    }
    assert_eq!(judge("rm -rf $TARGET"), [unknown("$TARGET")]);
    assert_eq!(judge("rm -rf ~/x"), [unknown("~/x")]);
    assert_eq!(judge("rm -rf .git"), [git_dir(".git")]);
    assert_eq!(judge("rm -rf sub/.GIT/hooks"), [git_dir("sub/.GIT/hooks")]);
    assert_eq!(judge("rm -rf ."), [git_dir(".")]);
    assert_eq!(judge("rm -rf .*"), [git_dir(".")]);
    assert_eq!(judge("rm -rf src/*.tmp"), [inside("src", true)]);
    assert_eq!(judge("rm -rf -- -x"), [inside("-x", false)]);
    assert_eq!(judge("ls | xargs rm -rf"), [unknown("{}")]);
    let find = |line: &str| verdicts(line, "find-delete", &root, &root);
    assert_eq!(
        find("find -L -O3 -D tree src ../x -name y -delete"),
        [inside("src", false), outside(dir.join("x"))]
    );
    assert_eq!(find("find -xdev -delete"), [git_dir(".")]);
}

#[test]
fn a_command_acts_where_the_line_went_before() {
    let dir = temp_dir();
    let root = dir.join("repo");
    std::fs::create_dir_all(root.join("sub/deep")).unwrap();
    let judge = |line: &str, rule: &str| verdicts(line, rule, &root, &root);
    let reset = |line: &str| judge(line, "git-reset-hard");
    assert_eq!(reset("git -C sub reset --hard"), [inside("sub", false)]);
    assert_eq!(
        reset("git -C sub -C deep reset --hard HEAD~1"),
        [inside("sub/deep", false)]
    );
    assert_eq!(
        reset("git --work-tree=../x reset --hard"),
        [outside(dir.join("x"))]
    );
    assert_eq!(
        reset("git -C $DIR reset --hard"),
        [TargetVerdict::Unknown { word: ".".into() }]
    );
    // The `cd` can fail, so both folders count.
    let both = [inside("build", false), outside(dir.join("build"))];
    assert_eq!(judge("cd ..; rm -rf build", "rm-recursive"), both);
    assert_eq!(
        judge("(cd ..); rm -rf build", "rm-recursive"),
        [inside("build", false)]
    );
    let both = [inside(".", false), inside("sub", false)];
    assert_eq!(judge("cd sub && git clean -fd", "git-clean"), both);
}

#[cfg(unix)]
#[test]
fn a_target_behind_a_link_is_judged_where_it_really_is() {
    let dir = temp_dir();
    let root = dir.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(dir.join("data/keep")).unwrap();
    std::os::unix::fs::symlink(dir.join("data"), root.join("link")).unwrap();
    let judge = |line: &str| verdicts(line, "rm-recursive", &root, &root);
    assert_eq!(judge("rm -rf link/keep"), [outside(dir.join("data/keep"))]);
    assert_eq!(judge("rm -rf link/"), [outside(dir.join("data"))]);
    assert_eq!(judge("rm -rf link/*"), [outside(dir.join("data"))]);
    // `..` after a link is the parent of what the link names, also when the shell went there.
    assert_eq!(judge("rm -rf link/../x"), [outside(dir.join("x"))]);
    assert_eq!(judge("cd link && rm -rf ../x"), [outside(dir.join("x"))]);
    // The link itself is a file of the workspace.
    assert_eq!(judge("rm -rf link"), [inside("link", false)]);
}
