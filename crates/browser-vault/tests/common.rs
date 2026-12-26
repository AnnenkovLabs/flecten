//! A made-up computer: its keychain is in memory and no system program runs.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::time::now_ms;
use fl_browser_vault::{
    HelperCall, Host, ImportedPassword, Library, LocalStorageItem, OriginStorage, SameSite,
    SavedPassword, StorageState, StoredCookie, System,
};
use fl_proto_services::browser::LoginDraft;
use rusqlite::Connection;

/// A computer whose key helpers answer with `run`.
pub fn host(
    home: &Path,
    system: System,
    run: impl Fn(&HelperCall) -> Option<String> + Send + Sync + 'static,
) -> Host {
    Host {
        home: home.to_owned(),
        system,
        env: Arc::new(|_| None),
        run: Arc::new(move |call, _| {
            let output = run(&call);
            Box::pin(async move { Ok(output) })
        }),
        now: Arc::new(now_ms),
    }
}

/// A computer that keeps the key in a file and must start nothing.
pub fn quiet(home: &Path) -> Host {
    let run = |call: &HelperCall| panic!("{} was started", call.program);
    let env = |name: &str| (name == "FLECTEN_SECRET_BACKEND").then(|| "file".to_owned());
    Host {
        env: Arc::new(env),
        ..host(home, System::Linux, run)
    }
}

pub fn library(dir: &Path) -> Library {
    Library::new(dir, quiet(dir))
}

#[derive(Default)]
pub struct Keychain {
    pub entries: Mutex<HashMap<String, String>>,
    pub arguments: Mutex<Vec<String>>,
    /// Milliseconds that the clock of the computer is ahead.
    pub ahead: AtomicI64,
}

/// Answers like secret-tool, `security` and the data protection of Windows.
pub fn with_keychain(system: System) -> (Host, Arc<Keychain>) {
    let keychain = Arc::new(Keychain::default());
    let (used, clock) = (keychain.clone(), keychain.clone());
    let mut host = host(Path::new("/nowhere"), system, move |call| {
        answer(&used, call)
    });
    host.now = Arc::new(move || now_ms() + clock.ahead.load(Ordering::Relaxed));
    (host, keychain)
}

fn answer(keychain: &Keychain, call: &HelperCall) -> Option<String> {
    let args: Vec<&str> = call.args.iter().map(String::as_str).collect();
    keychain
        .arguments
        .lock()
        .unwrap()
        .extend(call.args.iter().cloned());
    let input = call.input.clone().unwrap_or_default();
    let mut entries = keychain.entries.lock().unwrap();
    let after = |words: &[&str], flag: &str| {
        let at = words
            .iter()
            .position(|word| *word == flag)
            .expect("the flag is there");
        words[at + 1].trim_matches('"').to_owned()
    };
    match (call.program, args[0]) {
        ("secret-tool", "store") => drop(entries.insert(after(&args, "account"), input)),
        ("secret-tool", "clear") => drop(entries.remove(&after(&args, "account"))),
        ("secret-tool", _) => return entries.get(&after(&args, "account")).cloned(),
        ("security", "-i") => {
            let words: Vec<&str> = input.trim().split(' ').collect();
            let hex = after(&words, "-X");
            let bytes = (0..hex.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&hex[at..at + 2], 16));
            let value = String::from_utf8(bytes.map(Result::unwrap).collect()).unwrap();
            entries.insert(after(&words, "-a"), value);
        }
        ("security", "delete-generic-password") => drop(entries.remove(&after(&args, "-a"))),
        ("security", _) => return Some(entries.get(&after(&args, "-a"))?.clone() + "\n"),
        // Protecting reverses the bytes, so the file never holds the key itself.
        _ => {
            let mut bytes = STANDARD.decode(input.trim()).unwrap();
            bytes.reverse();
            return Some(STANDARD.encode(bytes) + "\r\n");
        }
    }
    Some(String::new())
}

pub fn cookie(name: &str, value: &str, domain: &str) -> StoredCookie {
    StoredCookie {
        name: name.to_owned(),
        value: value.to_owned(),
        domain: domain.to_owned(),
        path: "/".to_owned(),
        expires: -1.0,
        http_only: true,
        secure: true,
        same_site: SameSite::Lax,
        partition_key: None,
    }
}

/// Cookies of example.com and what it keeps in local storage.
pub fn state(cookies: &[(&str, &str)], local: &[(&str, &str)]) -> StorageState {
    let item = |(name, value): &(&str, &str)| LocalStorageItem {
        name: (*name).to_owned(),
        value: (*value).to_owned(),
    };
    let origin = OriginStorage {
        origin: "https://example.com".to_owned(),
        local_storage: local.iter().map(item).collect(),
    };
    StorageState {
        cookies: cookies
            .iter()
            .map(|(name, value)| cookie(name, value, ".example.com"))
            .collect(),
        origins: if local.is_empty() {
            Vec::new()
        } else {
            vec![origin]
        },
    }
}

pub fn password(site: &str, username: &str, password: &str) -> ImportedPassword {
    ImportedPassword {
        site: site.to_owned(),
        username: username.to_owned(),
        password: password.to_owned(),
        ..ImportedPassword::default()
    }
}

pub fn saved(site: &str, username: &str, password: &str) -> SavedPassword {
    let (site, username, password) = (site.to_owned(), username.to_owned(), password.to_owned());
    SavedPassword {
        site,
        username,
        password,
    }
}

/// Left open in WAL mode, so the rows are only in the `-wal` file, as in a running browser.
pub fn database(path: &Path, tables: &str) -> Connection {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let database = Connection::open(path).unwrap();
    let settings = "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;";
    database
        .execute_batch(&format!("{settings} {tables}"))
        .unwrap();
    database
}

pub fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[cfg(unix)]
pub fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// A login as the settings send it, with some fields changed.
pub fn draft(changes: serde_json::Value) -> LoginDraft {
    let mut draft = serde_json::json!({
        "title": "Example", "sites": ["https://www.example.com/sign-in"],
        "username": "ada@example.com", "password": "Tr0ub4dor&3-horse", "use": "ask",
    });
    for (name, value) in changes.as_object().unwrap() {
        draft[name] = value.clone();
    }
    LoginDraft::parse(draft).unwrap()
}
