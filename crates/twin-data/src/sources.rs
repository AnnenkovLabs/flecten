use std::ffi::OsString;
use std::path::{Path, PathBuf};

use fl_base::hash::sha256_hex;
use fl_base::paths::{home_dir, resolve_state_root};
use fl_base::redact::Redactor;
use fl_base::utf16;
use fl_proto_services::twin::{TwinSource, TwinSourceId, TwinSourceStatus};

/// Candidates that may wait for review.
pub const TWIN_MAX_CANDIDATES: usize = 12;
/// Entries the library holds.
pub const TWIN_MAX_PROFILE_ENTRIES: usize = 1000;
/// Largest session file that is read.
pub const FILE_LIMIT: u64 = 16 * 1024 * 1024;
/// Most filesystem entries one discovery visits.
pub const ENTRY_LIMIT: usize = 20_000;

/// One session file found by discovery.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceFile {
    pub path: PathBuf,
    /// Milliseconds since the epoch.
    pub modified: f64,
    pub session_id: String,
}

/// Words of the user taken from a history or a memory store.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceMessage {
    pub id: String,
    pub source_id: TwinSourceId,
    pub session_id: String,
    pub reference: String,
    pub text: String,
    pub digest: String,
    pub preceding_assistant: Option<String>,
    /// Steps the agent took before these words.
    pub before: Option<String>,
    /// Steps the agent took because of them.
    pub after: Option<String>,
    /// When the words were said, in epoch milliseconds. Absent for memory stores.
    pub said_at: Option<i64>,
}

/// What discovery found for one source.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceDiscovery {
    pub source: TwinSource,
    pub files: Vec<SourceFile>,
    pub databases: Vec<PathBuf>,
    pub cwd: PathBuf,
    pub home: PathBuf,
}

/// The folder a program was told to use by its environment. Only the profile of the user has one:
/// another home is read as it lies.
pub(crate) fn program_dir(home: &Path, variable: &str, inside_home: &str) -> PathBuf {
    let set = (home == home_dir()).then(|| std::env::var_os(variable));
    chosen_dir(home, set.flatten(), inside_home)
}

fn chosen_dir(home: &Path, set: Option<OsString>, inside_home: &str) -> PathBuf {
    set.filter(|value| !value.is_empty())
        .map_or_else(|| home.join(inside_home), PathBuf::from)
}

/// Every source that can be imported, before any scan.
pub fn source_definitions(cwd: &Path, home: &Path) -> Vec<TwinSource> {
    use TwinSourceId::*;
    let values = [
        (
            Claude,
            "Claude Code",
            program_dir(home, "CLAUDE_CONFIG_DIR", ".claude").join("projects"),
        ),
        (
            Codex,
            "Codex",
            program_dir(home, "CODEX_HOME", ".codex").join("sessions"),
        ),
        (Cursor, "Cursor", home.join(".cursor/chats")),
        (
            Omp,
            "Oh My Pi",
            program_dir(home, "PI_CODING_AGENT_DIR", ".omp/agent").join("sessions"),
        ),
        (
            Kilo,
            "Kilo Code",
            program_dir(home, "XDG_DATA_HOME", ".local/share").join("kilo"),
        ),
        (Deepseek, "DeepSeek Harness", home.join(".dsh/sessions")),
        (
            Opencode,
            "OpenCode",
            program_dir(home, "XDG_DATA_HOME", ".local/share").join("opencode"),
        ),
        (
            Hermes,
            "Hermes Agent",
            program_dir(home, "HERMES_HOME", ".hermes").join("sessions"),
        ),
        (
            Commandcode,
            "Command Code",
            home.join(".commandcode/projects"),
        ),
        (Flecten, "Flecten", resolve_state_root(cwd).join("sessions")),
    ];
    values
        .into_iter()
        .map(|(id, name, path)| TwinSource {
            id,
            name: name.to_owned(),
            path: path.to_string_lossy().into_owned(),
            available: false,
            sessions: 0,
            selected: false,
            status: TwinSourceStatus::NotScanned,
            warnings: Vec::new(),
        })
        .collect()
}

/// `text` without credentials and known secrets.
pub(crate) fn safe(text: &str, secrets: &[String]) -> String {
    Redactor::new(secrets).text(text).into_owned()
}

/// Longer words keep their start and their end, where a remark about a paste stands.
pub fn clip_words(text: &str) -> String {
    const LIMIT: usize = 16_000;
    if utf16::len(text) <= LIMIT {
        return text.to_owned();
    }
    let (head, tail) = (
        utf16::head(text, LIMIT / 2),
        utf16::tail(text, LIMIT / 2 - 3),
    );
    format!("{head}\n…\n{tail}")
}

impl SourceMessage {
    /// A message whose identity is the digest of `identity`.
    pub(crate) fn new(
        source_id: TwinSourceId,
        session_id: String,
        reference: String,
        text: String,
        identity: &str,
    ) -> Self {
        let digest = sha256_hex(identity.as_bytes());
        Self {
            id: format!("source-{}-{}", source_id.as_str(), &digest[..24]),
            source_id,
            session_id,
            reference,
            text,
            digest,
            preceding_assistant: None,
            before: None,
            after: None,
            said_at: None,
        }
    }
}

/// A short stable name for a session.
pub(crate) fn session_key(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_folder_can_be_moved_and_long_words_keep_both_ends() {
        let home = Path::new("/home/u");
        assert_eq!(
            chosen_dir(home, Some("/elsewhere".into()), ".codex"),
            Path::new("/elsewhere")
        );
        assert_eq!(
            chosen_dir(home, Some("".into()), ".codex"),
            home.join(".codex")
        );
        let long = format!("start {} end", "x".repeat(20_000));
        let clipped = clip_words(&long);
        assert_eq!(utf16::len(&clipped), 16_000);
        assert!(clipped.starts_with("start ") && clipped.ends_with(" end"));
    }
}
