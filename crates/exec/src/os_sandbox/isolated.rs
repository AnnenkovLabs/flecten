//! A process that may look but not touch.

use std::path::{Path, PathBuf};

use fl_base::paths::canonical_existing_path;
use fl_ports::{DEFAULT_PROTECTED_READ_PREFIXES, OsSandbox, browser_folder};

use super::protection::hide;
use super::{Arguments, bubblewrap, is_inside, unique};

/// Sockets that would give a process without rights control over the host.
const CONTROL_SOCKETS: [&str; 3] = [
    "/run/docker.sock",
    "/run/podman/podman.sock",
    "/var/run/docker.sock",
];

/// Files with secrets in every readable root, and the paths the policy denies itself.
pub(super) fn denied_paths(policy: &OsSandbox, home: &Path) -> Vec<PathBuf> {
    let defaults = policy.read_only_paths.iter().flat_map(|root| {
        DEFAULT_PROTECTED_READ_PREFIXES.map(|prefix| match prefix.strip_prefix("~/") {
            Some(below_home) => home.join(below_home),
            None => root.join(prefix),
        })
    });
    let given = policy.read_denied_paths.iter().cloned();
    unique(defaults.chain([browser_folder()]).chain(given))
}

/// The arguments of `bwrap` before the command. The home folder is empty except for the listed
/// roots, which are read-only; only the workspace and the temporary folder can be written. Other
/// processes of the host cannot be seen.
pub(super) fn arguments(policy: &OsSandbox, cwd: &Path, home: &Path) -> Vec<String> {
    let real = |path: &Path| canonical_existing_path(path).ok();
    let mut args = Arguments::default();
    args.flags(&["--ro-bind", "/", "/"]);
    match &policy.temporary_directory {
        Some(folder) => args.paths("--bind", &[folder, Path::new("/tmp")]),
        None => args.flags(&["--tmpfs", "/tmp"]),
    }
    let real_home = real(home).unwrap_or_else(|| home.to_owned());
    args.paths("--tmpfs", &[&real_home]);
    if Path::new("/run/user").exists() {
        args.flags(&["--tmpfs", "/run/user"]);
    }
    for socket in CONTROL_SOCKETS
        .iter()
        .filter_map(|path| real(Path::new(path)))
    {
        if !socket.is_dir() {
            hide(&socket, &mut args);
        }
    }
    let roots = unique(policy.read_only_paths.iter().filter_map(|root| real(root)));
    for root in &roots {
        args.paths("--ro-bind", &[root, root]);
    }
    let denied = denied_paths(policy, home)
        .into_iter()
        .filter_map(|path| real(&path));
    for path in unique(denied) {
        // Nothing else of the home folder and of /tmp is left to hide.
        let is_gone = path.starts_with(&real_home) || path.starts_with("/tmp");
        if !is_gone || roots.iter().any(|root| is_inside(&path, root)) {
            hide(&path, &mut args);
        }
    }
    args.paths("--bind", &[&policy.workspace_root, &policy.workspace_root]);
    args.flags(&["--unshare-pid", "--proc", "/proc", "--dev", "/dev"]);
    bubblewrap::finish(args, policy, cwd)
}

#[cfg(all(test, unix))]
mod tests {
    use super::arguments;
    use fl_base::testing::temp_dir;
    use fl_ports::OsSandbox;
    use std::fs;

    #[test]
    fn only_the_desk_is_writable_and_secrets_of_the_project_are_gone() {
        let root = temp_dir();
        let home = root.join("home");
        let (project, desk) = (home.join("project"), home.join("desk"));
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&desk).unwrap();
        fs::write(project.join(".env"), "KEY=1").unwrap();
        fs::write(home.join("outside"), "").unwrap();
        let policy = OsSandbox {
            workspace_root: desk.clone(),
            read_only_paths: vec![project.clone(), project.clone(), root.join("gone")],
            read_denied_paths: vec![home.join("outside")],
            isolated: true,
            ..OsSandbox::default()
        };
        let line = arguments(&policy, &desk, &home).join(" ");
        let (home, project, desk) = (home.display(), project.display(), desk.display());
        assert!(line.starts_with(&format!("--ro-bind / / --tmpfs /tmp --tmpfs {home} ")));
        let read_only = format!("--ro-bind {project} {project}");
        assert_eq!(line.matches(&read_only).count(), 1);
        assert!(line.ends_with(&format!(
            "{read_only} --ro-bind /dev/null {project}/.env --bind {desk} {desk} --unshare-pid \
             --proc /proc --dev /dev --unshare-net --chdir {desk} --die-with-parent --"
        )));
        assert!(!line.contains("outside"));
    }
}
