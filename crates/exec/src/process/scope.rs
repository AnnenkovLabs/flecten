use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

#[cfg(unix)]
use super::ProcessEntry;

const VARIABLE: &str = "FLECTEN_PROCESS_SCOPE";

static SCOPES: LazyLock<Mutex<HashMap<u32, Arc<Members>>>> = LazyLock::new(Mutex::default);

struct Members {
    /// `NAME=token`, as it stands in the environment of a member.
    #[cfg_attr(windows, allow(dead_code))]
    identity: String,
    /// Processes that were read without the token, by the time they started. The environment is
    /// inherited, so none of them joins later and a scan reads only what is new.
    #[cfg(target_os = "linux")]
    strangers: Mutex<HashMap<u32, u64>>,
}

/// An identity that every process of a command inherits: it survives `setsid` and a parent that
/// ended before the next look.
pub struct ProcessScope {
    token: String,
}

impl ProcessScope {
    /// For a command that ends with this process, even after a crash: see `end_orphans`.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        #[cfg(unix)]
        let token = format!("{}.{}", *super::orphans::SELF, fl_base::hash::uuid());
        #[cfg(not(unix))]
        let token = fl_base::hash::uuid();
        Self { token }
    }

    /// For a command whose processes may go on when this one has ended.
    pub fn lasting() -> Self {
        Self {
            token: fl_base::hash::uuid(),
        }
    }

    /// The variable the command must be started with.
    pub fn variable(&self) -> (&'static str, &str) {
        (VARIABLE, &self.token)
    }

    /// The processes with this identity belong to `root` until its tree is killed.
    pub fn attach(&self, root: u32) {
        let members = Members {
            identity: format!("{VARIABLE}={}", self.token),
            #[cfg(target_os = "linux")]
            strangers: Mutex::default(),
        };
        lock(&SCOPES).insert(root, Arc::new(members));
    }
}

pub(super) fn release(root: u32) {
    lock(&SCOPES).remove(&root);
}

/// The processes of `all` that carry the identity of `root`.
#[cfg(target_os = "linux")]
pub(super) fn members(root: u32, all: &[ProcessEntry]) -> Vec<u32> {
    let Some(scope) = lock(&SCOPES).get(&root).cloned() else {
        return Vec::new();
    };
    let known = std::mem::take(&mut *lock(&scope.strangers));
    let mut strangers = HashMap::with_capacity(all.len());
    let mut members = Vec::new();
    for entry in all {
        if entry.pid != root && known.get(&entry.pid) == Some(&entry.started) {
            strangers.insert(entry.pid, entry.started);
            continue;
        }
        let Some(environment) = environment(entry.pid) else {
            continue;
        };
        let identity = scope.identity.as_bytes();
        if environment
            .split(|&byte| byte == 0)
            .any(|variable| variable == identity)
        {
            members.push(entry.pid);
        } else if !environment.is_empty() {
            strangers.insert(entry.pid, entry.started);
        }
    }
    *lock(&scope.strangers) = strangers;
    members
}

#[cfg(target_os = "macos")]
pub(super) fn members(root: u32, all: &[ProcessEntry]) -> Vec<u32> {
    let Some(scope) = lock(&SCOPES).get(&root).cloned() else {
        return Vec::new();
    };
    parse_scopes(&listing(all), &scope.identity)
}

/// The processes of `all` that carry any identity, with its token. Those that carry the one of
/// this process stay out: the command that started it is not its own.
#[cfg(unix)]
pub(super) fn tokens(all: &[ProcessEntry]) -> Vec<(u32, String)> {
    let inherited = std::env::var(VARIABLE).ok();
    let mut found = read_tokens(all);
    found.retain(|(_, token)| Some(token) != inherited.as_ref());
    found
}

#[cfg(target_os = "linux")]
fn read_tokens(all: &[ProcessEntry]) -> Vec<(u32, String)> {
    let token = |entry: &ProcessEntry| {
        let environment = environment(entry.pid)?;
        let value = environment.split(|&byte| byte == 0).find_map(|variable| {
            variable
                .strip_prefix(VARIABLE.as_bytes())?
                .strip_prefix(b"=")
        })?;
        Some((entry.pid, String::from_utf8_lossy(value).into_owned()))
    };
    all.iter().filter_map(token).collect()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn read_tokens(all: &[ProcessEntry]) -> Vec<(u32, String)> {
    parse_fields(&listing(all), |field| {
        let value = field.strip_prefix(VARIABLE)?.strip_prefix('=')?;
        Some(value.to_owned())
    })
}

/// Nothing for a process that ended or changed its user since it was listed.
#[cfg(target_os = "linux")]
fn environment(pid: u32) -> Option<Vec<u8>> {
    std::fs::read(format!("/proc/{pid}/environ")).ok()
}

/// `ps` on macOS shows the inherited environment after the command.
#[cfg(all(unix, not(target_os = "linux")))]
fn listing(all: &[ProcessEntry]) -> String {
    if all.is_empty() || cfg!(not(target_os = "macos")) {
        return String::new();
    }
    let pids: Vec<String> = all.iter().map(|entry| entry.pid.to_string()).collect();
    let listing = super::native::tool_output(
        "/bin/ps",
        &["eww", "-p", &pids.join(","), "-o", "pid=,command="],
        std::time::Duration::from_secs(1),
    );
    listing.unwrap_or_default()
}

/// The exact token tells a member.
#[cfg(any(target_os = "macos", test))]
fn parse_scopes(listing: &str, identity: &str) -> Vec<u32> {
    parse_fields(listing, |field| (field == identity).then_some(()))
        .into_iter()
        .map(|(pid, ())| pid)
        .collect()
}

/// The processes with a field that `read` takes, and the first such field.
#[cfg(any(all(unix, not(target_os = "linux")), test))]
fn parse_fields<T>(listing: &str, read: impl Fn(&str) -> Option<T>) -> Vec<(u32, T)> {
    listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ').filter(|field| !field.is_empty());
            let pid = fields.next()?.parse().ok().filter(|&pid| pid > 0)?;
            Some((pid, fields.find_map(&read)?))
        })
        .collect()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::parse_scopes;

    #[test]
    fn a_member_carries_the_exact_token() {
        let listing = "  12 bash -c x FLECTEN_PROCESS_SCOPE=abc PATH=/bin\n\
                       13 bash FLECTEN_PROCESS_SCOPE=abcd\n\
                       x FLECTEN_PROCESS_SCOPE=abc\n\
                       0 FLECTEN_PROCESS_SCOPE=abc\n\
                       14 node FLECTEN_PROCESS_SCOPE=abc\n";
        assert_eq!(parse_scopes(listing, "FLECTEN_PROCESS_SCOPE=abc"), [12, 14]);
    }
}
