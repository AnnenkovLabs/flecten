//! What a line of Lines may never touch.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::Error;
use fl_base::testing::temp_dir;
use fl_events::approval::{
    PermissionAction as Action, PermissionDecision, PermissionPolicy as Policy, PermissionRequest,
    PermissionRule,
};
use fl_policy::{
    CLOSED_NOTE, CriticalPathInput, CriticalPaths, LinesRefusal, PROJECT_NOTE, Platform,
    READ_ONLY_NOTE, RuleEngine, RuleEngineOptions, critical_paths,
};
use fl_ports::{LinesPolicy, PermissionEngine};

use crate::support::{child, options, rule};

fn paths_of(
    platform: Platform,
    home: &str,
    env: &[(&str, &str)],
    profile: Option<&str>,
) -> CriticalPaths {
    let env = |name: &str| {
        let found = env.iter().find(|(known, _)| *known == name);
        found.map(|(_, value)| (*value).to_owned())
    };
    critical_paths(&CriticalPathInput {
        platform,
        home,
        env: &env,
        profile,
    })
}

fn has(list: &[String], expected: &[&str]) {
    for path in expected {
        assert!(list.iter().any(|known| known == path), "{path} in {list:?}");
    }
}

#[test]
fn knows_the_critical_places_of_each_system() {
    let linux = paths_of(Platform::Linux, "/home/u", &[], Some("/home/u/.flecten"));
    has(
        &linux.closed,
        &[
            "/root",
            "/etc/shadow",
            "/home/u/.ssh",
            "/home/u/.mozilla",
            "/home/u/.var/app/com.google.Chrome",
            "/home/u/.flecten/remote",
            "/home/u/.flecten/browser",
        ],
    );
    has(
        &linux.read_only,
        &["/etc", "/usr", "/var", "/home/u/.npmrc", "/home/u/.bashrc"],
    );
    assert_eq!(linux.writable, ["/var/tmp"]);

    let env = [("TMPDIR", "/private/var/folders/ab/T")];
    let mac = paths_of(Platform::MacOs, "/Users/u", &env, None);
    has(
        &mac.closed,
        &[
            "/private/var/root",
            "/Library/Keychains",
            "/Users/u/.aws",
            "/Users/u/.flecten/browser",
            "/Users/u/Library/Keychains",
            "/Users/u/Library/Application Support/Google/Chrome",
        ],
    );
    let read_only = [
        "/System",
        "/Applications",
        "/private/var",
        "/Users/u/Library/LaunchAgents",
    ];
    has(&mac.read_only, &read_only);
    assert_eq!(mac.writable, ["/private/var/folders/ab/T", "/private/tmp"]);

    let env = [
        ("SystemRoot", "C:\\Windows"),
        ("SystemDrive", "C:"),
        ("ProgramData", "C:\\ProgramData"),
        ("APPDATA", "C:\\Users\\u\\AppData\\Roaming"),
        ("LOCALAPPDATA", "C:\\Users\\u\\AppData\\Local"),
        ("ProgramFiles", "C:\\Program Files"),
        ("TEMP", "C:\\Users\\u\\AppData\\Local\\Temp"),
    ];
    let windows = paths_of(Platform::Windows, "C:\\Users\\u", &env, None);
    has(
        &windows.closed,
        &[
            "C:\\Windows\\System32\\config",
            "C:\\Users\\u\\.ssh",
            "C:\\Users\\u\\AppData\\Roaming\\Microsoft\\Credentials",
            "C:\\Users\\u\\AppData\\Local\\Google\\Chrome",
        ],
    );
    let read_only = [
        "C:\\Windows",
        "C:\\Program Files",
        "C:\\Users\\u\\Documents\\WindowsPowerShell",
        "C:\\Users\\u\\.docker\\config.json",
        "C:\\Users\\u\\.gitconfig",
    ];
    has(&windows.read_only, &read_only);
    assert_eq!(windows.writable, ["C:\\Users\\u\\AppData\\Local\\Temp"]);

    for paths in [linux, mac, windows] {
        assert!(
            !paths
                .closed
                .iter()
                .any(|path| paths.read_only.contains(path))
        );
    }
}

/// Limits of the session "line" as the app builds them.
struct Limits(LinesRefusal);

impl LinesPolicy for Limits {
    fn owns(&self, session_id: Option<&str>) -> bool {
        session_id == Some("line")
    }

    fn rules(&self) -> Vec<PermissionRule> {
        vec![rule(Action::ExternalPath, Policy::Allow)]
    }

    fn closed(&self) -> Vec<String> {
        Vec::new()
    }

    fn read_only(&self) -> Vec<String> {
        Vec::new()
    }

    fn writable(&self) -> Vec<String> {
        Vec::new()
    }

    fn projects(&self) -> Vec<String> {
        Vec::new()
    }

    fn refuse(&self, request: &PermissionRequest, path: &Path) -> Option<PermissionDecision> {
        self.0.refuse(request, path)
    }
}

fn request(action: Action, session: &str, path: &str) -> PermissionRequest {
    PermissionRequest {
        path: Some(path.into()),
        session_id: Some(session.into()),
        ..PermissionRequest::new(action, "tool", "/")
    }
}

fn text(path: impl AsRef<Path>) -> String {
    path.as_ref().to_string_lossy().into_owned()
}

#[test]
fn a_line_is_refused_whatever_the_rules_say_and_a_person_is_not() {
    let dir = temp_dir();
    let system = dir.join("system");
    for folder in ["home/.ssh", "system/tmp", "project"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    let paths = CriticalPaths {
        closed: vec![text(dir.join("home/.ssh"))],
        read_only: vec![text(&system)],
        writable: vec![text(system.join("tmp"))],
    };
    let refusal = LinesRefusal::new(&paths, Arc::new(|| Ok(Vec::new())));
    let all = [
        Action::Read,
        Action::Write,
        Action::Shell,
        Action::ExternalPath,
    ];
    let mut rules = all
        .map(|action| rule(action, Policy::Allow).into_baseline())
        .to_vec();
    rules[3].policy = Policy::Ask;
    let lines: Arc<dyn LinesPolicy> = Arc::new(Limits(refusal));
    let engine = RuleEngine::new(
        RuleEngineOptions {
            lines: Some(lines),
            ..options(rules)
        },
        None,
        None,
    );
    let key = text(dir.join("home/.ssh/id_ed25519"));
    for action in all {
        let refused = engine.check(&request(action, "line", &key));
        assert_eq!(refused.policy, Policy::Deny);
        assert_eq!(
            refused.reason,
            format!("tool ({}): {CLOSED_NOTE}", action.as_str())
        );
        let below = child(vec![rule(action, Policy::Allow)], &engine);
        assert_eq!(
            below.check(&request(action, "line", &key)).policy,
            Policy::Deny
        );
    }
    assert_eq!(
        engine.check(&request(Action::Read, "person", &key)).policy,
        Policy::Allow
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("home/.ssh"), dir.join("innocent")).unwrap();
        let through = request(Action::Read, "line", &text(dir.join("innocent/id_ed25519")));
        assert_eq!(engine.check(&through).policy, Policy::Deny);
    }

    let hosts = text(system.join("hosts"));
    assert_eq!(
        engine.check(&request(Action::Read, "line", &hosts)).policy,
        Policy::Allow
    );
    let refused = engine.check(&request(Action::Write, "line", &hosts));
    assert_eq!(refused.reason, format!("tool (write): {READ_ONLY_NOTE}"));
    let temporary = text(system.join("tmp/x"));
    assert_eq!(
        engine
            .check(&request(Action::Write, "line", &temporary))
            .policy,
        Policy::Allow
    );

    let elsewhere = text(dir.join("project"));
    let outside = |session| {
        engine
            .check(&request(Action::ExternalPath, session, &elsewhere))
            .policy
    };
    assert_eq!(
        (outside("line"), outside("person")),
        (Policy::Allow, Policy::Ask)
    );
    assert!(engine.lines_policy(Some("line")).is_some());
    assert!(
        child(Vec::new(), &engine)
            .lines_policy(Some("line"))
            .is_some()
    );
    assert!(engine.lines_policy(Some("person")).is_none());
}

#[test]
fn secret_names_are_closed_anywhere_and_control_files_of_known_projects_are_read_only() {
    let dir = temp_dir();
    let project = dir.join("other");
    std::fs::create_dir_all(project.join(".git")).unwrap();
    let known = Arc::new(Mutex::new(Ok(vec![text(&project)])));
    let source = known.clone();
    let projects = Arc::new(move || source.lock().unwrap().clone());
    let refusal = LinesRefusal::new(&CriticalPaths::default(), projects);
    let refuse = |action, path: &Path| {
        let refused = refusal.refuse(&request(action, "line", &text(path)), path);
        refused.map(|refused| refused.reason)
    };
    let note = |action: &str, note: &str| Some(format!("tool ({action}): {note}"));
    assert_eq!(
        refuse(Action::Read, &project.join(".env")),
        note("read", CLOSED_NOTE)
    );
    let anywhere = Path::new("/srv/anywhere/secrets.json");
    assert_eq!(refuse(Action::Write, anywhere), note("write", CLOSED_NOTE));
    assert_eq!(refuse(Action::Read, &project.join(".git/config")), None);
    assert_eq!(
        refuse(Action::Write, &project.join(".git/config")),
        note("write", PROJECT_NOTE)
    );
    assert_eq!(refuse(Action::Write, &project.join("notes.txt")), None);
    // The list is read fresh; without it nothing is certain.
    *known.lock().unwrap() = Err(Error::invalid("Cannot read the project index"));
    let refused = refuse(Action::Write, &project.join("notes.txt"));
    assert_eq!(refused, note("write", "Cannot read the project index"));
}

#[cfg(unix)]
#[test]
fn a_place_the_system_does_not_resolve_stays_closed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    let locked = dir.join("locked");
    std::fs::create_dir_all(locked.join("vault")).unwrap();
    std::os::unix::fs::symlink(locked.join("vault"), dir.join("way")).unwrap();
    let mode =
        |mode| std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let is_unreadable = std::fs::metadata(locked.join("vault")).is_err();
    let paths = CriticalPaths {
        closed: vec![text(locked.join("vault"))],
        ..CriticalPaths::default()
    };
    let refusal = LinesRefusal::new(&paths, Arc::new(|| Ok(Vec::new())));
    let refused = |path: &Path| refusal.refuse(&request(Action::Read, "line", &text(path)), path);
    let direct = refused(&locked.join("vault/key"));
    let linked = refused(&dir.join("way/key"));
    mode(0o700);
    assert!(direct.is_some());
    // Root reads everything, so there the link simply leads to the closed place.
    assert!(linked.is_some(), "{is_unreadable}");
}
