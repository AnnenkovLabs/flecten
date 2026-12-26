use std::path::{Path, PathBuf};

use fl_base::hash::sha256_hex;
use fl_base::paths::resolve_state_root;
use fl_base::redact::Redactor;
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

/// Every source that can be imported, before any scan.
pub fn source_definitions(cwd: &Path, home: &Path) -> Vec<TwinSource> {
    use TwinSourceId::*;
    let values = [
        (Claude, "Claude Code", home.join(".claude/projects")),
        (Codex, "Codex", home.join(".codex/sessions")),
        (Cursor, "Cursor", home.join(".cursor/chats")),
        (Omp, "Oh My Pi", home.join(".omp/agent/sessions")),
        (Kilo, "Kilo Code", home.join(".local/share/kilo")),
        (Deepseek, "DeepSeek Harness", home.join(".dsh/sessions")),
        (Opencode, "OpenCode", home.join(".local/share/opencode")),
        (Hermes, "Hermes Agent", home.join(".hermes/sessions")),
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
        }
    }
}

/// A short stable name for a session.
pub(crate) fn session_key(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}
