//! The paths, programs and hosts a session may use.

use std::path::{Path, PathBuf};

use fl_base::paths::home_dir;
use fl_base::testing::{TempDir, temp_dir};
use fl_policy::{WorkspacePolicy, WorkspacePolicyOptions};
use fl_ports::{MemoryAccess, SandboxDecision, SandboxPolicy};

/// A project with a folder next to it.
fn workspace() -> (TempDir, PathBuf, PathBuf) {
    let dir = temp_dir();
    let (root, outside) = (dir.join("project"), dir.join("outside"));
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "secret\n").unwrap();
    (dir, root, outside)
}

fn policy(root: &Path) -> WorkspacePolicy {
    WorkspacePolicy::new(options(root))
}

fn options(root: &Path) -> WorkspacePolicyOptions {
    WorkspacePolicyOptions {
        workspace_root: root.to_owned(),
        ..WorkspacePolicyOptions::default()
    }
}

async fn read(policy: &dyn SandboxPolicy, path: impl AsRef<Path>) -> SandboxDecision {
    policy.check_read(path.as_ref()).await
}

async fn write(policy: &dyn SandboxPolicy, path: impl AsRef<Path>) -> SandboxDecision {
    policy.check_write(path.as_ref()).await
}

#[tokio::test]
async fn refuses_paths_outside_the_workspace() {
    let (_dir, root, outside) = workspace();
    let policy = policy(&root);
    let secret = outside.join("secret.txt");
    let shown = secret.display().to_string();
    // Paths of Windows are named as the rules spell them.
    let shown = if cfg!(windows) {
        shown.replace('\\', "/").to_lowercase()
    } else {
        shown
    };
    let decision = read(&policy, "../outside/secret.txt").await;
    let expected = format!(
        "Read \"{shown}\" denied: path is outside the workspace (\"{}\").",
        root.display()
    );
    assert_eq!((decision.allowed, decision.reason), (false, expected));
    assert!(!write(&policy, "../outside/secret.txt").await.allowed);
    assert!(!read(&policy, " ").await.allowed);
    assert!(!read(&policy, "a\0b").await.allowed);

    let open = policy.with_external_paths(std::slice::from_ref(&outside));
    assert!(read(&*open, &secret).await.allowed);
    assert!(write(&*open, outside.join("new.txt")).await.allowed);
    // Protected files stay protected in a folder that was opened.
    assert!(!read(&*open, outside.join(".env")).await.allowed);
    assert!(!write(&*open, outside.join(".git/config")).await.allowed);
}

#[cfg(unix)]
#[tokio::test]
async fn refuses_links_that_leave_the_workspace() {
    use std::os::unix::fs::symlink;
    let (_dir, root, outside) = workspace();
    let policy = policy(&root);
    symlink(&outside, root.join("escape")).unwrap();
    symlink(outside.join("secret.txt"), root.join("leak.txt")).unwrap();
    symlink(outside.join("later.txt"), root.join("dangling")).unwrap();
    let folder = read(&policy, "escape/secret.txt").await;
    assert!(!folder.allowed && folder.reason.contains("outside the workspace"));
    let file = read(&policy, "leak.txt").await;
    assert!(!file.allowed && file.reason.contains("symlink"));
    // Writing through it would create a file outside.
    let dangling = write(&policy, "dangling").await;
    let reason = "Write \"dangling\" could not be verified: could not resolve symlink.";
    assert_eq!(
        (dangling.allowed, dangling.reason.as_str()),
        (false, reason)
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_workspace_opened_through_a_link_knows_its_files_by_both_names() {
    let (dir, root, _) = workspace();
    let link = dir.join("link");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    let policy = policy(&link);
    for path in ["new.txt".into(), link.join("new.txt"), root.join("new.txt")] {
        assert!(write(&policy, &path).await.allowed, "{path:?}");
    }
    assert!(!write(&policy, root.join(".git/config")).await.allowed);
}

#[tokio::test]
async fn protects_settings_instructions_and_secrets() {
    let (_dir, root, _) = workspace();
    let policy = policy(&root);
    // docs/SECURITY.md names these.
    for path in [
        ".git/config",
        "AGENTS.md",
        "flecten.config.json",
        ".flecten/sessions/run/events.jsonl",
        ".liquid/config.json",
        "secrets.json",
        ".env",
        ".env.local",
        ".env.development",
        ".env.production",
        ".env.test",
        "~/.ssh/config",
        "~/.aws/config",
    ] {
        assert!(!write(&policy, path).await.allowed, "{path}");
    }
    assert!(write(&policy, "src/main.ts").await.allowed);
    assert!(read(&policy, ".git/config").await.allowed);
    let home = home_dir();
    for path in [
        ".flecten/secrets.json".into(),
        ".env".into(),
        home.join(".ssh/id_rsa"),
        home.join(".aws/credentials"),
        "~/.ssh/id_rsa".into(),
    ] {
        assert!(!read(&policy, &path).await.allowed, "{path:?}");
    }
    let own = WorkspacePolicyOptions {
        read_deny_prefixes: vec!["private".into()],
        write_deny_prefixes: vec!["generated".into()],
        ..options(&root)
    };
    let own = WorkspacePolicy::new(own);
    let denied = read(&own, "private/a").await;
    assert!(
        !denied.allowed
            && denied
                .reason
                .ends_with("denied: protected path \"private\".")
    );
    assert!(!write(&own, "generated/a").await.allowed);
    assert!(read(&own, "generated/a").await.allowed);
}

#[tokio::test]
async fn the_memory_tool_may_write_the_file_that_file_tools_may_not() {
    let (_dir, root, _) = workspace();
    let plain = policy(&root);
    assert!(!write(&plain, ".flecten/memory.json").await.allowed);
    assert!(plain.check_memory(MemoryAccess::Write).await.allowed);
    assert!(plain.check_memory(MemoryAccess::Read).await.allowed);
    let write_deny_prefixes = vec![".flecten/memory.json".into()];
    let closed = WorkspacePolicy::new(WorkspacePolicyOptions {
        write_deny_prefixes,
        ..options(&root)
    });
    assert!(!closed.check_memory(MemoryAccess::Write).await.allowed);
    assert!(closed.check_memory(MemoryAccess::Read).await.allowed);
}

#[cfg(unix)]
#[tokio::test]
async fn a_protected_link_protects_its_name_and_its_target() {
    use std::os::unix::fs::symlink;
    let (_dir, root, _) = workspace();
    let policy = policy(&root);
    let rules = root.join("AGENTS.md");
    std::fs::write(root.join("ordinary.txt"), "instructions").unwrap();
    std::fs::write(root.join("elsewhere.txt"), "different").unwrap();
    symlink(root.join("ordinary.txt"), &rules).unwrap();
    assert!(!write(&policy, "AGENTS.md").await.allowed);
    assert!(!write(&policy, "ordinary.txt").await.allowed);
    std::fs::remove_file(&rules).unwrap();
    symlink(root.join("elsewhere.txt"), &rules).unwrap();
    assert!(!write(&policy, "elsewhere.txt").await.allowed);
    assert!(write(&policy, "ordinary.txt").await.allowed);
}

#[test]
fn checks_the_programs_and_hosts_of_a_command() {
    let (_dir, root, outside) = workspace();
    let offline = policy(&root);
    let denied = |command: &str| {
        let decision = offline.check_shell(command, None);
        assert!(!decision.allowed, "{command}");
        decision.reason
    };
    assert!(offline.check_shell("ls src", None).allowed);
    assert_eq!(
        denied("sudo ls"),
        "Shell: \"sudo\" requires privileges unavailable in the sandbox."
    );
    let network = "Shell: \"curl\" uses the network; network access is disabled.";
    for command in [
        "curl https://x.y",
        "env A=1 curl https://x.y",
        "sh -c 'curl https://x.y'",
        "ls | xargs curl",
    ] {
        assert_eq!(denied(command), network);
    }
    denied("timeout 5 sudo ls");
    denied("");
    let place = fl_base::paths::resolve(Path::new("/etc/passwd"));
    assert_eq!(
        denied("cat /etc/passwd"),
        format!(
            "Shell: path \"{}\" is outside allowed workspace roots.",
            place.display()
        )
    );
    denied("cat ~/notes.txt");
    assert!(offline.check_shell("cat ./a > ./b", None).allowed);
    let reads_outside = "cat ./secret.txt";
    assert!(!offline.check_shell(reads_outside, Some(&outside)).allowed);
    let open = offline.with_external_paths(std::slice::from_ref(&outside));
    assert!(open.check_shell(reads_outside, Some(&outside)).allowed);
    let network = offline.check_network("example.com");
    assert_eq!(
        network.reason,
        "Network: network access is disabled by sandbox policy."
    );

    let env_allowlist = vec!["PATH".into()];
    let online = WorkspacePolicyOptions {
        allow_network: true,
        env_allowlist,
        ..options(&root)
    };
    let online = WorkspacePolicy::new(online);
    assert!(online.check_shell("curl https://example.com", None).allowed);
    assert!(online.check_network("example.com").allowed);
    assert!(!online.check_network(" ").allowed);
    assert_eq!(online.env_allowlist(), ["PATH"]);
}

#[test]
fn the_folder_of_the_agent_browser_is_closed_wherever_the_profile_is() {
    let root = temp_dir();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sandbox::browser_process",
            "--ignored",
            "--nocapture",
        ])
        .env("FLECTEN_PROFILE", root.join("profile"))
        .env("BROWSER_TEST_ROOT", &*root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The process under test, not a test. Only the rule for the browser can refuse here: the whole
/// folder is the workspace.
#[tokio::test]
#[ignore = "started by the test with a profile of its own"]
async fn browser_process() {
    let Some(root) = std::env::var_os("BROWSER_TEST_ROOT").map(PathBuf::from) else {
        return;
    };
    let policy = policy(&root);
    for path in [
        root.join("profile/browser/logins.json"),
        "~/.flecten/browser/logins.json".into(),
    ] {
        let decision = read(&policy, &path).await;
        assert!(
            decision.reason.contains("protected path"),
            "{}",
            decision.reason
        );
    }
    assert!(!write(&policy, "profile/browser/logins.json").await.allowed);
    assert!(read(&policy, "profile/plain.txt").await.allowed);
}
