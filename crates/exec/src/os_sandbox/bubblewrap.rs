use std::path::{Path, PathBuf};

use fl_ports::OsSandbox;

use super::{Arguments, isolated, opens, protection, toolchains, unique};

/// The arguments of `bwrap` before the command. A later mount hides an earlier one, so their order
/// decides what is writable.
pub(super) fn arguments(policy: &OsSandbox, cwd: &Path) -> Vec<String> {
    if policy.isolated {
        return isolated::arguments(policy, cwd, &fl_base::paths::home_dir());
    }
    let temporary = Path::new("/tmp");
    // The commands of a teammate may write everywhere, except for the places bound back below.
    let everywhere = opens(&policy.writable_paths, "/");
    let mut args = Arguments::default();
    args.flags(&[if everywhere { "--bind" } else { "--ro-bind" }, "/", "/"]);
    if opens(&policy.writable_paths, "/tmp") {
        args.flags(&["--bind", "/tmp", "/tmp"]);
    } else if let Some(folder) = &policy.temporary_directory {
        args.paths("--bind", &[folder, temporary]);
    } else {
        args.flags(&["--tmpfs", "/tmp"]);
    }
    let workspace = &policy.workspace_root;
    if !workspace.as_os_str().is_empty() && workspace != temporary {
        args.paths("--bind", &[workspace, workspace]);
    }
    if !everywhere {
        for cache in toolchains::caches(&fl_base::paths::home_dir()) {
            args.paths("--bind", &[&cache, &cache]);
        }
    }
    for path in unique(policy.writable_paths.iter().cloned()) {
        let bound = path == Path::new("/") || path == temporary || path == *workspace;
        if !bound && path.exists() {
            args.paths("--bind", &[&path, &path]);
        }
    }
    let read_only = policy
        .read_only_paths
        .iter()
        .filter(|path| !path.as_os_str().is_empty() && path.exists())
        .map(|path| fl_base::paths::real_path(path).unwrap_or_else(|_| path.clone()))
        .filter(|path| path != temporary);
    for path in unique(read_only) {
        args.paths("--ro-bind", &[&path, &path]);
    }
    let writable_again: &[PathBuf] = if everywhere {
        &policy.writable_paths
    } else {
        &[]
    };
    protection::bubblewrap_arguments(policy, writable_again, &mut args);
    // Lines work with the whole computer, its programs included.
    if !everywhere {
        args.flags(&["--unshare-pid"]);
    }
    args.flags(&["--proc", "/proc", "--dev", "/dev"]);
    for device in toolchains::devices() {
        args.paths("--dev-bind-try", &[&device, &device]);
    }
    finish(args, policy, cwd)
}

/// The end that every command line of `bwrap` has.
pub(super) fn finish(mut args: Arguments, policy: &OsSandbox, cwd: &Path) -> Vec<String> {
    if !policy.allow_network {
        args.flags(&["--unshare-net"]);
    }
    args.paths("--chdir", &[cwd]);
    args.flags(&["--die-with-parent", "--"]);
    args.0
}

#[cfg(all(test, unix))]
mod tests {
    use super::arguments;
    use fl_base::testing::temp_dir;
    use fl_ports::OsSandbox;
    use std::fs;
    use std::path::Path;

    fn text(path: &Path) -> String {
        path.to_str().unwrap().to_owned()
    }

    /// Where `flag path path` stands.
    fn binds(args: &[String], flag: &str, path: &Path) -> Vec<usize> {
        let path = text(path);
        args.windows(3)
            .enumerate()
            .filter(|(_, part)| part[0] == flag && part[1] == path && part[2] == path)
            .map(|(at, _)| at)
            .collect()
    }

    #[test]
    fn opens_the_workspace_and_what_is_listed() {
        let root = temp_dir();
        let (project, cache, shared) = (
            root.join("project"),
            root.join("cache"),
            root.join("shared"),
        );
        for folder in [&project, &cache, &shared] {
            fs::create_dir(folder).unwrap();
        }
        let policy = OsSandbox {
            workspace_root: project.clone(),
            writable_paths: vec![cache.clone(), project.clone(), root.join("missing")],
            read_only_paths: vec![shared.clone(), root.join("gone")],
            ..OsSandbox::default()
        };
        let args = arguments(&policy, &project);
        assert_eq!(args[..5], ["--ro-bind", "/", "/", "--tmpfs", "/tmp"]);
        assert_eq!(binds(&args, "--bind", &project).len(), 1);
        assert_eq!(binds(&args, "--bind", &cache).len(), 1);
        assert!(!binds(&args, "--ro-bind", &shared).is_empty());
        assert!(binds(&args, "--bind", &root.join("missing")).is_empty());
        assert!(binds(&args, "--ro-bind", &root.join("gone")).is_empty());
        let devices = ["--unshare-pid", "--proc", "/proc", "--dev", "/dev"];
        assert!(args.windows(devices.len()).any(|part| part == devices));
        let end = [
            "--unshare-net",
            "--chdir",
            project.to_str().unwrap(),
            "--die-with-parent",
            "--",
        ];
        assert_eq!(args[args.len() - end.len()..], end);
        let open = OsSandbox {
            allow_network: true,
            temporary_directory: Some(cache.clone()),
            ..policy
        };
        let args = arguments(&open, &project);
        assert!(!args.contains(&"--unshare-net".to_owned()));
        assert_eq!(
            args[3..6],
            ["--bind".to_owned(), text(&cache), "/tmp".to_owned()]
        );
        // An opened system folder stays the real one.
        let shared = OsSandbox {
            writable_paths: vec!["/tmp".into()],
            ..open
        };
        assert_eq!(
            arguments(&shared, &project)[3..6],
            ["--bind", "/tmp", "/tmp"]
        );
    }

    #[test]
    fn protected_files_are_bound_back_and_secrets_hidden() {
        let root = temp_dir();
        let project = root.join("project");
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::create_dir(project.join("private")).unwrap();
        fs::write(project.join("AGENTS.md"), "").unwrap();
        fs::write(project.join(".env"), "").unwrap();
        fs::write(root.join("real.json"), "").unwrap();
        std::os::unix::fs::symlink("../real.json", project.join("secrets.json")).unwrap();
        let policy = OsSandbox {
            workspace_root: project.clone(),
            read_denied_paths: vec![project.join("private")],
            ..OsSandbox::default()
        };
        let args = arguments(&policy, &project);
        let open = binds(&args, "--bind", &project)[0];
        for name in [".git", "AGENTS.md", ".env"] {
            assert!(
                binds(&args, "--ro-bind", &project.join(name))[0] > open,
                "{name}"
            );
        }
        let hidden = |path: &Path| {
            let path = text(path);
            args.windows(3)
                .any(|part| part[..2] == ["--ro-bind", "/dev/null"] && part[2] == path)
        };
        assert!(hidden(&project.join(".env")));
        // A link cannot be mounted onto, so the file behind it is hidden.
        assert!(hidden(&root.join("real.json")));
        assert!(!args.contains(&text(&project.join("secrets.json"))));
        let private = text(&project.join("private"));
        let folder = ["--tmpfs", &private, "--remount-ro", &private];
        assert!(args.windows(4).any(|part| part == folder));
    }

    #[test]
    fn a_writable_folder_inside_a_protected_one_keeps_its_own_protection() {
        let root = temp_dir();
        let outer = root.join("outer");
        let inner = outer.join("inner");
        fs::create_dir_all(inner.join(".git")).unwrap();
        let policy = OsSandbox {
            workspace_root: inner.clone(),
            writable_paths: vec!["/".into(), inner.clone()],
            read_only_paths: vec![outer.clone()],
            ..OsSandbox::default()
        };
        let args = arguments(&policy, &inner);
        assert_eq!(args[..3], ["--bind", "/", "/"]);
        let last = |flag, path: &Path| *binds(&args, flag, path).last().unwrap();
        assert!(last("--ro-bind", &outer) < last("--bind", &inner));
        assert!(last("--bind", &inner) < last("--ro-bind", &inner.join(".git")));
    }
}
