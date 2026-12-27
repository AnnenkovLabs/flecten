use std::fs;
use std::path::{Path, PathBuf};

use fl_base::json::quote;
use fl_base::paths::{canonical_path, home_dir, resolve_from};
use fl_ports::OsSandbox;

use super::{is_inside, isolated, opens, protection, toolchains, unique};

const SYSTEM_READ_PATHS: [&str; 14] = [
    "/System",
    "/Library",
    "/Applications/Xcode.app",
    "/usr/lib",
    "/usr/local",
    "/usr/local/lib",
    "/opt/homebrew",
    "/bin",
    "/sbin",
    "/usr/bin",
    "/usr/sbin",
    "/private/var/db/dyld",
    "/private/etc",
    "/etc",
];

const HEAD: &str = "(version 1)
(deny default)

(allow process-exec)
(allow process-fork)
(allow signal (target self))
(allow sysctl-read)
(allow mach-lookup)

(allow file-ioctl file-read-metadata
  (literal \"/dev\")
  (regex #\"^/dev/ttys[0-9]+$\")
)
";

/// The profile of `sandbox-exec`. The last rule that fits wins.
// ponytail: it limits no processor time, memory or number of processes and does not filter hosts.
// Extend it only with tests on macOS, since the order of rules is no documented contract.
pub(super) fn profile(policy: &OsSandbox) -> String {
    let temporary = policy.temporary_directory.iter();
    // An isolated command sees nothing of the home folder.
    let home = (!policy.isolated).then(home_dir);
    let everywhere = opens(&policy.writable_paths, "/");
    let caches = home.iter().filter(|_| !everywhere);
    let caches = caches.flat_map(|home| toolchains::caches(home));
    let writable = unique(
        [&policy.workspace_root]
            .into_iter()
            .chain(&policy.writable_paths)
            .chain(temporary)
            .flat_map(|path| [path.clone(), real(path)])
            .chain(caches),
    );
    let protection = protection::protection(policy);
    let read_only = &protection.read_only;
    let readable = unique(
        SYSTEM_READ_PATHS
            .iter()
            .chain(&["/tmp", "/private/tmp"])
            .map(PathBuf::from)
            .chain([policy.workspace_root.clone()])
            .chain(git_folders(&policy.workspace_root))
            .chain(home.iter().flat_map(|home| toolchains::home_tools(home)))
            .chain(writable.iter().cloned())
            .chain(read_only.iter().cloned()),
    );
    let mut profile = HEAD.to_owned();
    let mut rule = |head: &str, before: &[&str], paths: &[&PathBuf], after: &[&str]| {
        profile.push_str(&format!("\n({head}\n"));
        for literal in before {
            profile.push_str(&format!("  {literal}\n"));
        }
        for path in paths {
            let path = quote(&path.to_string_lossy());
            profile.push_str(&format!("  (subpath {path})\n"));
        }
        for literal in after {
            profile.push_str(&format!("  {literal}\n"));
        }
        profile.push_str(")\n");
    };
    rule(
        "allow file-read*",
        &["(literal \"/\")"],
        &readable.iter().collect::<Vec<_>>(),
        &[
            "(literal \"/dev/null\")",
            "(literal \"/dev/zero\")",
            "(subpath \"/dev/fd\")",
            "(literal \"/dev/stdin\")",
            "(literal \"/dev/stdout\")",
            "(literal \"/dev/stderr\")",
            "(literal \"/dev/urandom\")",
            "(literal \"/dev/random\")",
            "(literal \"/dev/tty\")",
            // A program finds the name of its terminal by looking through the folder.
            "(literal \"/dev\")",
            "(regex #\"^/dev/ttys[0-9]+$\")",
            "(literal \"/private/var/select/sh\")",
        ],
    );
    rule(
        "allow file-write*",
        &[
            "(literal \"/dev/null\")",
            "(literal \"/dev/tty\")",
            "(subpath \"/dev/fd\")",
            "(literal \"/dev/stdout\")",
            "(literal \"/dev/stderr\")",
            "(subpath \"/tmp\")",
            "(subpath \"/private/tmp\")",
        ],
        &writable.iter().collect::<Vec<_>>(),
        &[],
    );
    // An isolated command writes only to its desk, which lies inside a read-only root; everything
    // else is closed from the start.
    if !read_only.is_empty() && !policy.isolated {
        rule(
            "deny file-write*",
            &[],
            &read_only.iter().collect::<Vec<_>>(),
            &[],
        );
        if writable.iter().any(|path| path == Path::new("/")) {
            // The listed folders are open again inside the read-only places, but not their own
            // protected files.
            let open: Vec<_> = writable
                .iter()
                .filter(|path| *path != Path::new("/"))
                .collect();
            rule("allow file-write*", &[], &open, &[]);
            let guarded: Vec<_> = read_only
                .iter()
                .filter(|path| open.iter().any(|root| is_inside(path, root)))
                .collect();
            if !guarded.is_empty() {
                rule("deny file-write*", &[], &guarded, &[]);
            }
        }
    }
    let isolated = if policy.isolated {
        isolated::denied_paths(policy, &home_dir())
    } else {
        Vec::new()
    };
    let denied = unique(
        protection
            .read_denied
            .iter()
            .cloned()
            .chain(isolated.iter().map(|path| real(path)))
            .chain(
                protection::closed(policy)
                    .into_iter()
                    .filter(|place| place.opened.is_empty())
                    .map(|place| place.path),
            ),
    );
    if !denied.is_empty() {
        rule(
            "deny file-read*",
            &[],
            &denied.iter().collect::<Vec<_>>(),
            &[],
        );
    }
    let network = if policy.allow_network {
        "allow"
    } else {
        "deny"
    };
    profile + &format!("\n({network} network*)\n")
}

fn real(path: &Path) -> PathBuf {
    canonical_path(path).unwrap_or_else(|_| path.to_owned())
}

/// The folders of git outside a linked worktree.
pub(crate) fn git_folders(workspace: &Path) -> Vec<PathBuf> {
    let read = |path: &Path| fs::read_to_string(path).ok();
    let Some(link) = read(&workspace.join(".git")) else {
        return Vec::new();
    };
    let Some(folder) = link.trim().strip_prefix("gitdir:") else {
        return Vec::new();
    };
    let folder = resolve_from(workspace, Path::new(folder.trim()));
    let common = match read(&folder.join("commondir")) {
        Some(common) => Some(resolve_from(&folder, Path::new(common.trim()))),
        None => folder
            .parent()
            .filter(|parent| parent.ends_with("worktrees"))
            .and_then(Path::parent)
            .map(Path::to_owned),
    };
    [folder]
        .into_iter()
        .chain(common)
        .flat_map(|path| [path.clone(), real(&path)])
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::profile;
    use fl_ports::OsSandbox;

    fn policy() -> OsSandbox {
        OsSandbox {
            workspace_root: "/work/pro\"ject".into(),
            writable_paths: vec!["/work/cache".into()],
            read_only_paths: vec!["/work/shared".into()],
            ..OsSandbox::default()
        }
    }

    #[test]
    fn closes_what_is_not_opened() {
        let text = profile(&policy());
        assert!(text.starts_with("(version 1)\n(deny default)\n\n(allow process-exec)\n"));
        assert!(
            text.contains("\n\n(allow file-read*\n  (literal \"/\")\n  (subpath \"/System\")\n")
        );
        assert!(text.contains("  (subpath \"/work/pro\\\"ject\")\n"));
        assert!(text.contains("  (subpath \"/work/cache\")\n"));
        let allow = text.find("(allow file-write*").unwrap();
        let deny = text.find("(deny file-write*").unwrap();
        assert!(allow < deny);
        assert!(text[deny..].contains("  (subpath \"/work/shared\")\n"));
        assert!(text[deny..].contains("  (subpath \"/work/pro\\\"ject/.git\")\n"));
        assert!(text.contains("\n)\n\n(deny file-read*\n"));
        assert!(text.ends_with(")\n\n(deny network*)\n"));
        let open = OsSandbox {
            allow_network: true,
            ..policy()
        };
        assert!(profile(&open).ends_with(")\n\n(allow network*)\n"));
    }

    #[cfg(unix)]
    #[test]
    fn a_project_opened_through_a_link_is_open_by_its_own_name() {
        let dir = fl_base::testing::temp_dir();
        let (project, link) = (dir.join("project"), dir.join("link"));
        std::fs::create_dir(&project).unwrap();
        std::os::unix::fs::symlink(&project, &link).unwrap();
        let text = profile(&OsSandbox {
            workspace_root: link,
            ..OsSandbox::default()
        });
        let name = fl_base::paths::real_path(&project).unwrap();
        assert!(
            text.contains(&format!("(subpath \"{}\")", name.display())),
            "{text}"
        );
    }

    #[test]
    fn folders_opened_inside_protected_places_keep_their_protected_files() {
        let wide = OsSandbox {
            writable_paths: vec!["/".into(), "/work/shared/open".into()],
            ..policy()
        };
        let text = profile(&wide);
        let rules: Vec<_> = text
            .match_indices("file-write*")
            .map(|(at, _)| at)
            .collect();
        assert_eq!(rules.len(), 4);
        assert!(text[rules[2]..rules[3]].contains("(subpath \"/work/shared/open\")"));
        assert!(!text[rules[2]..rules[3]].contains("(subpath \"/\")"));
        assert!(text[rules[3]..].contains("(subpath \"/work/shared/open/.env\")"));
        assert!(!text[rules[3]..].contains("(subpath \"/work/shared\")"));
    }

    #[test]
    fn an_isolated_command_reads_no_secrets_of_its_roots() {
        let isolated = OsSandbox {
            isolated: true,
            ..policy()
        };
        let text = profile(&isolated);
        assert!(!text.contains("(deny file-write*"));
        let deny = text.find("(deny file-read*").unwrap();
        assert!(text[deny..].contains("(subpath \"/work/shared/.env\")"));
    }

    #[test]
    fn a_linked_worktree_reads_the_repository_it_belongs_to() {
        let dir = fl_base::testing::temp_dir();
        let own = dir.join("main/.git/worktrees/copy");
        let copy = dir.join("copy");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join(".git"), format!("gitdir: {}\n", own.display())).unwrap();
        for with_common in [false, true] {
            if with_common {
                std::fs::write(own.join("commondir"), "../..\n").unwrap();
            }
            let text = profile(&OsSandbox {
                workspace_root: copy.clone(),
                ..OsSandbox::default()
            });
            let read = &text[..text.find("(allow file-write*").unwrap()];
            let common = dir.join("main/.git");
            for folder in [
                own.to_str().unwrap(),
                common.to_str().unwrap(),
                "/opt/homebrew",
                "/usr/local",
            ] {
                assert!(
                    read.contains(&format!("(subpath \"{folder}\")")),
                    "{folder}"
                );
            }
        }
    }
}
