//! Places outside the project that a program needs without naming them.

use std::path::{Path, PathBuf};

use fl_base::env;

use crate::destructive::git_options;
use crate::shell::{parse_shell, program_name, programs};

const DOCKER_SOCKET: &str = "/var/run/docker.sock";
/// Subcommands of git that sign in to a server.
const GIT_REMOTE: [&str; 5] = ["push", "fetch", "pull", "clone", "ls-remote"];

/// The closed places the programs of a command stand on: the socket of Docker, and the sign-in of
/// GitHub that `gh` keeps for itself and for git. Only what exists is named, so that nobody is
/// asked about a program that is not set up.
pub fn implied_paths(command: &str, home: &Path) -> Vec<PathBuf> {
    let (mut docker, mut github) = (false, false);
    for command in parse_shell(command).commands {
        for program in programs(&command.argv) {
            let Some((name, words)) = program.split_first() else {
                continue;
            };
            match program_name(&name.value).as_str() {
                "docker" | "docker-compose" => docker = true,
                "gh" => github = true,
                "git" => {
                    let subcommand = git_options(words).0.first();
                    github |= subcommand.is_some_and(|word| GIT_REMOTE.contains(&&*word.value));
                }
                _ => {}
            }
        }
    }
    let mut paths = Vec::new();
    if docker {
        paths.push(PathBuf::from(DOCKER_SOCKET));
    }
    let folder = home.join(".config/gh");
    if github && let Ok(hosts) = std::fs::read_to_string(folder.join("hosts.yml")) {
        paths.push(folder);
        // Without a token in the file it is in the keyring, which the session bus leads to.
        let in_file = hosts
            .lines()
            .any(|line| line.trim_start().starts_with("oauth_token:"));
        let runtime = env::text("XDG_RUNTIME_DIR").filter(|_| !in_file);
        paths.extend(runtime.map(|runtime| Path::new(&runtime).join("bus")));
    }
    paths.retain(|path| path.exists());
    paths
}

#[cfg(test)]
mod tests {
    use super::implied_paths;
    use fl_base::testing::temp_dir;

    #[test]
    fn the_sign_in_of_github_is_named_for_the_programs_that_use_it() {
        let home = temp_dir();
        assert!(implied_paths("gh pr create", &home).is_empty());
        let folder = home.join(".config/gh");
        std::fs::create_dir_all(&folder).unwrap();
        let hosts = "github.com:\n    oauth_token: x\n    user: me\n";
        std::fs::write(folder.join("hosts.yml"), hosts).unwrap();
        for command in [
            "gh pr create",
            "cd a && git -C b push origin main",
            "timeout 9 gh api user",
        ] {
            let paths = implied_paths(command, &home);
            assert_eq!(paths, std::slice::from_ref(&folder), "{command}");
        }
        for command in ["git status", "echo gh", "git commit -m push"] {
            assert!(implied_paths(command, &home).is_empty(), "{command}");
        }
    }
}
