use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{Abort, BoxFuture, Error, Result, abortable, codes, fs, json, strings, utf16};

pub const DAEMON_NAME: &str = "flectend";
pub const DAEMON_PROTOCOL_VERSION: u32 = 1;
pub const DAEMON_HOST: &str = "127.0.0.1";
/// The daemon and its clients find each other through these files of the profile.
pub const DAEMON_RECORD_FILE: &str = "flectend.json";
pub const DAEMON_LOCK_FILE: &str = "flectend.lock";
pub const DAEMON_SUBPROTOCOL: &str = "flecten.v1";
pub const DAEMON_BEARER_SUBPROTOCOL_PREFIX: &str = "flecten.bearer.";
/// A client that closes its socket with this code lets go of the workspace on purpose.
pub const DAEMON_RELEASE_CLOSE_CODE: u16 = 1000;
/// WebSocket Service Restart: look for the replacement instead of the old address.
pub const DAEMON_RESTART_CLOSE_CODE: u16 = 1012;

const MIN_TOKEN: usize = 32;
const MAX_TEXT: usize = 512;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// How clients reach the daemon of a profile. It holds the token, so it has no debug text.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonRecord {
    pub name: String,
    pub pid: u32,
    pub url: String,
    pub token: String,
    pub protocol_version: u32,
    pub version: String,
    /// Names this instance of the daemon.
    pub epoch: String,
    pub started_at: String,
    /// The desktop app started it and stops it again.
    #[serde(default, deserialize_with = "only_true")]
    pub owned: bool,
}

fn only_true<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(deserializer)? == true)
}

/// A place in the event stream of one daemon instance, as `<epoch>-<cursor>`.
pub fn format_cursor(epoch: &str, cursor: u64) -> String {
    format!("{epoch}-{cursor}")
}

/// Reads `<epoch>-<cursor>`; nothing for any other text.
pub fn parse_cursor(value: &str) -> Option<(&str, u64)> {
    let (epoch, digits) = value.rsplit_once('-')?;
    let fits = utf16::len(value) <= 128 && digits.len() <= 16 && strings::is_digits(digits);
    let cursor = digits
        .parse()
        .ok()
        .filter(|cursor| *cursor <= MAX_SAFE_INTEGER)?;
    (fits && !epoch.is_empty()).then_some((epoch, cursor))
}

pub fn daemon_record_path(profile: &Path) -> PathBuf {
    profile.join(DAEMON_RECORD_FILE)
}

/// Checks the text of a record; nothing when it cannot be trusted.
pub fn parse_daemon_record(text: &str) -> Option<DaemonRecord> {
    let record: DaemonRecord = json::parse_as(text).ok()?;
    let url = loopback_origin(&record.url)?;
    let is_text = |text: &str| !text.is_empty() && utf16::len(text) <= MAX_TEXT;
    let is_valid = record.name == DAEMON_NAME
        && record.pid > 0
        && record.protocol_version > 0
        && utf16::len(&record.token) >= MIN_TOKEN
        && [
            &record.token,
            &record.version,
            &record.epoch,
            &record.started_at,
        ]
        .into_iter()
        .all(|text| is_text(text));
    is_valid.then_some(DaemonRecord { url, ..record })
}

/// A client sends its token to this address, so it can only be a port of this machine.
fn loopback_origin(url: &str) -> Option<String> {
    let port = url.strip_prefix("http://127.0.0.1:")?;
    let port = port.strip_suffix('/').unwrap_or(port);
    let number = port
        .parse::<u16>()
        .ok()
        .filter(|_| strings::is_digits(port))?;
    // Port 80 is not part of an origin, so an address that names it has no port.
    (number != 80).then(|| format!("http://{DAEMON_HOST}:{number}"))
}

/// The record of the profile's daemon, or nothing when there is none to trust.
pub fn read_daemon_record(profile: &Path) -> Option<DaemonRecord> {
    parse_daemon_record(&fs::read_text(&daemon_record_path(profile), 64 * 1024).ok()?)
}

/// Writes the record so that only the user can read it.
pub fn write_daemon_record(profile: &Path, record: &DaemonRecord) -> Result<()> {
    let text = serde_json::to_string(record)? + "\n";
    fs::write_atomic_sync(&daemon_record_path(profile), text.as_bytes(), Some(0o600))
}

/// After an accepted restart: asks `locate` until another authenticated instance than `previous`
/// answers, for at most 30 seconds.
pub fn wait_for_replacement<'a>(
    previous: &'a DaemonRecord,
    locate: &'a (dyn Fn() -> BoxFuture<'a, Option<DaemonRecord>> + Send + Sync),
    abort: &Abort,
) -> BoxFuture<'a, Result<DaemonRecord>> {
    let late = Error::new(codes::TIMEOUT, "the replacement host did not start in time");
    let abort = abort.with_timeout_reason(Duration::from_secs(30), late);
    let search = async move {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let found = locate().await;
            let is_new = |record: &DaemonRecord| {
                record.pid != previous.pid && record.epoch != previous.epoch
            };
            if let Some(record) = found.filter(is_new) {
                return Ok(record);
            }
        }
    };
    abortable(Box::pin(search), &abort)
}
