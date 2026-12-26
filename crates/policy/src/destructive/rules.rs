//! The table of commands that destroy something.

use std::sync::LazyLock;

/// What a destructive command can reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestructiveReach {
    /// Files that a shell checkpoint can capture and undo.
    Workspace,
    /// Remotes, git history, containers, disks or the system. No local undo exists, so the user
    /// confirms by name.
    Outside,
}

/// What the positional words of a command name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operands {
    Paths,
    /// Only the words before the first option are paths, as in `find dir -name x`.
    LeadingPaths,
    /// The command acts on the whole working tree and its words are revisions, as in
    /// `git reset --hard HEAD~1`.
    Tree,
}

/// A command that destroys something.
#[derive(Debug)]
pub struct DestructiveRule {
    pub id: String,
    pub program: &'static str,
    /// Words after the program, compared exactly: `["stash", "drop"]`.
    pub subcommand: &'static [&'static str],
    /// Sets of options, one of which must be given in full; none for any command.
    pub flags: &'static [&'static [&'static str]],
    /// Starts of a positional word that count as such an option: `git push origin +main`.
    pub operand_flags: &'static [char],
    pub label: &'static str,
    pub reach: DestructiveReach,
    pub operands: Operands,
    /// Without a path the command acts on the current directory, as `git clean -f` does.
    pub empty_means_cwd: bool,
    /// The command can delete the `.git` directory itself, which no snapshot holds.
    pub deletes_git_dir: bool,
    /// False when the snapshot always covers it; the rule only tells the snapshot what to include.
    pub confirm: bool,
}

const DISK_PROGRAMS: [&str; 18] = [
    "dd",
    "mkfs",
    "mkfs.ext2",
    "mkfs.ext3",
    "mkfs.ext4",
    "mkfs.xfs",
    "mkfs.btrfs",
    "mkfs.vfat",
    "mkfs.fat",
    "mkfs.ntfs",
    "mke2fs",
    "newfs",
    "shred",
    "wipefs",
    "fdisk",
    "sfdisk",
    "gdisk",
    "parted",
];
const CONTAINER_SUBCOMMANDS: [&[&str]; 10] = [
    &["rm"],
    &["rmi"],
    &["system", "prune"],
    &["volume", "rm"],
    &["volume", "prune"],
    &["container", "prune"],
    &["image", "prune"],
    &["network", "prune"],
    &["container", "rm"],
    &["image", "rm"],
];
const POWER_PROGRAMS: [&str; 4] = ["shutdown", "reboot", "halt", "poweroff"];

fn rule(id: &str, program: &'static str, label: &'static str) -> DestructiveRule {
    DestructiveRule {
        id: id.into(),
        program,
        subcommand: &[],
        flags: &[],
        operand_flags: &[],
        label,
        reach: DestructiveReach::Outside,
        operands: Operands::Paths,
        empty_means_cwd: false,
        deletes_git_dir: false,
        confirm: true,
    }
}

/// A command that acts on files of the workspace.
fn files(id: &str, program: &'static str, label: &'static str) -> DestructiveRule {
    DestructiveRule {
        reach: DestructiveReach::Workspace,
        ..rule(id, program, label)
    }
}

/// A subcommand that needs no option to destroy something.
fn sub(
    id: &str,
    program: &'static str,
    subcommand: &'static [&'static str],
    label: &'static str,
) -> DestructiveRule {
    DestructiveRule {
        subcommand,
        ..rule(id, program, label)
    }
}

/// The rules every shell command is checked against.
pub static DEFAULT_DESTRUCTIVE_RULES: LazyLock<Vec<DestructiveRule>> = LazyLock::new(|| {
    let mut rules = vec![
        DestructiveRule {
            confirm: false,
            ..files("rm-files", "rm", "Delete files")
        },
        DestructiveRule {
            flags: &[&["-r"], &["-R"], &["--recursive"]],
            deletes_git_dir: true,
            ..files("rm-recursive", "rm", "Recursive delete")
        },
        DestructiveRule {
            subcommand: &["clean"],
            flags: &[&["-f"], &["--force"]],
            empty_means_cwd: true,
            ..files("git-clean", "git", "Delete untracked files")
        },
        DestructiveRule {
            subcommand: &["clean"],
            flags: &[&["-x"], &["-X"]],
            empty_means_cwd: true,
            ..files("git-clean-ignored", "git", "Delete ignored files")
        },
        DestructiveRule {
            subcommand: &["reset"],
            flags: &[&["--hard"]],
            operands: Operands::Tree,
            ..files("git-reset-hard", "git", "Hard reset working tree and HEAD")
        },
        DestructiveRule {
            flags: &[
                &["-f"],
                &["--force"],
                &["--force-with-lease"],
                &["--mirror"],
                &["-d"],
                &["--delete"],
                &["--prune"],
            ],
            operand_flags: &['+', ':'],
            ..sub(
                "git-push-force",
                "git",
                &["push"],
                "Force-push remote history",
            )
        },
        sub("gh-pr-merge", "gh", &["pr", "merge"], "Merge pull request"),
        DestructiveRule {
            flags: &[
                &["-D"],
                &["-d", "-f"],
                &["-d", "--force"],
                &["--delete", "-f"],
                &["--delete", "--force"],
            ],
            ..sub(
                "git-branch-delete",
                "git",
                &["branch"],
                "Force-delete branch",
            )
        },
        sub(
            "git-stash-drop",
            "git",
            &["stash", "drop"],
            "Drop stash entry",
        ),
        sub(
            "git-stash-clear",
            "git",
            &["stash", "clear"],
            "Clear all stashes",
        ),
        sub(
            "git-filter-branch",
            "git",
            &["filter-branch"],
            "Rewrite Git history",
        ),
        sub(
            "git-filter-repo",
            "git",
            &["filter-repo"],
            "Rewrite Git history",
        ),
        sub(
            "git-reflog-expire",
            "git",
            &["reflog", "expire"],
            "Expire reflog",
        ),
    ];
    rules.extend(DISK_PROGRAMS.map(|name| rule(&format!("disk-{name}"), name, "Raw disk write")));
    for program in ["docker", "podman"] {
        rules.extend(CONTAINER_SUBCOMMANDS.map(|subcommand| {
            let id = format!("{program}-{}", subcommand.join("-"));
            sub(&id, program, subcommand, "Delete containers or volumes")
        }));
    }
    rules.extend([
        sub(
            "kubectl-delete",
            "kubectl",
            &["delete"],
            "Delete cluster resources",
        ),
        sub(
            "helm-uninstall",
            "helm",
            &["uninstall"],
            "Uninstall Helm release",
        ),
        sub("helm-delete", "helm", &["delete"], "Uninstall Helm release"),
        sub(
            "terraform-destroy",
            "terraform",
            &["destroy"],
            "Destroy infrastructure",
        ),
        sub("npm-publish", "npm", &["publish"], "Publish package"),
        sub("npm-unpublish", "npm", &["unpublish"], "Unpublish package"),
        sub("pnpm-publish", "pnpm", &["publish"], "Publish package"),
        sub("cargo-publish", "cargo", &["publish"], "Publish package"),
        sub(
            "gh-repo-delete",
            "gh",
            &["repo", "delete"],
            "Delete repository",
        ),
        sub(
            "gh-release-delete",
            "gh",
            &["release", "delete"],
            "Delete release",
        ),
        sub("aws-s3-rm", "aws", &["s3", "rm"], "Delete S3 objects"),
        sub("aws-s3-rb", "aws", &["s3", "rb"], "Remove S3 bucket"),
        DestructiveRule {
            flags: &[&["-r"]],
            ..rule("crontab-remove", "crontab", "Clear crontab")
        },
    ]);
    rules.extend(POWER_PROGRAMS.map(|name| {
        rule(
            &format!("system-{name}"),
            name,
            "Shut down or reboot system",
        )
    }));
    rules.push(DestructiveRule {
        flags: &[&["-delete"]],
        operands: Operands::LeadingPaths,
        empty_means_cwd: true,
        deletes_git_dir: true,
        ..files("find-delete", "find", "Delete matched files")
    });
    rules
});

/// A redirection to a device, which no program names.
pub(super) static DEVICE_RULE: LazyLock<DestructiveRule> =
    LazyLock::new(|| rule("device-write", ">", "Write to device"));
