use std::any::Any;
use std::error::Error as StdError;
use std::fmt;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What other code decides on. A crate declares its own: `const HAS_CHANGES: Code = Code::new("has_changes")`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Code(&'static str);

impl Code {
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl Serialize for Code {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

/// The codes that more than one crate decides on.
pub mod codes {
    use super::Code;

    pub const INVALID_INPUT: Code = Code::new("invalid_input");
    pub const PROVIDER_FAILED: Code = Code::new("provider_failed");
    pub const CONTEXT_OVERFLOW: Code = Code::new("context_overflow");
    pub const PROVIDER_LIMIT: Code = Code::new("provider_limit");
    pub const CANCELLED: Code = Code::new("cancelled");
    pub const TIMEOUT: Code = Code::new("timeout");
    pub const PROJECT_LOCKED: Code = Code::new("project_locked");
    /// Another process holds a file lock and did not let go in time.
    pub const FILE_LOCKED: Code = Code::new("file_locked");
    pub const INVALID_JSON: Code = Code::new("invalid_json");
    pub const TOO_LARGE: Code = Code::new("too_large");
    pub const NOT_A_FILE: Code = Code::new("not_a_file");
    pub const NOT_FOUND: Code = Code::new("not_found");
    pub const ALREADY_EXISTS: Code = Code::new("already_exists");
    pub const PERMISSION_DENIED: Code = Code::new("permission_denied");
    /// Any other operating system failure; `Error::io_error` has the kind.
    pub const IO: Code = Code::new("io");
    /// A defect of the program: a panic, a broken invariant.
    pub const INTERNAL: Code = Code::new("internal");
}

/// Whether asking again can help, and how long to wait first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Retry {
    pub allowed: bool,
    pub after: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    Rate,
    FiveHour,
    Weekly,
    Billing,
    ModelQuota,
}

/// Detail of `PROVIDER_LIMIT`: the kind and, when known, the reset time in epoch milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub kind: LimitKind,
    pub reset_at: Option<i64>,
}

/// Detail of a provider without an API key: the variable that would hold it, for the settings hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingKey {
    pub provider: String,
    pub env: String,
}

/// Detail of `PROJECT_LOCKED`: the live core that works in the project and its lock file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectLocked {
    pub pid: u32,
    pub path: std::path::PathBuf,
}

/// The one error of the core: `code` is for decisions, `message` for people.
#[derive(Clone)]
pub struct Error {
    pub code: Code,
    pub message: String,
    more: Option<Box<More>>,
}

#[derive(Clone, Default)]
struct More {
    status: Option<u16>,
    retry: Option<Retry>,
    data: Option<Value>,
    detail: Option<Arc<dyn Any + Send + Sync>>,
    source: Option<Arc<dyn StdError + Send + Sync>>,
}

impl Error {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            more: None,
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(codes::INVALID_INPUT, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(codes::INTERNAL, message)
    }

    pub fn cancelled() -> Self {
        Self::new(codes::CANCELLED, "cancelled")
    }

    pub fn timeout(after: Duration) -> Self {
        let text = crate::json::js_number(after.as_millis() as f64 / 1000.0);
        Self::new(codes::TIMEOUT, format!("timed out after {text} s"))
    }

    /// A provider limit ended the run.
    pub fn limit(message: impl Into<String>, kind: LimitKind, reset_at: Option<i64>) -> Self {
        Self::new(codes::PROVIDER_LIMIT, message).with_detail(Limit { kind, reset_at })
    }

    pub fn missing_key(provider: &str, env: &str) -> Self {
        Self::new(
            codes::PROVIDER_FAILED,
            format!(
                "provider \"{provider}\" needs {env}; set it in the environment or in settings"
            ),
        )
        .with_detail(MissingKey {
            provider: provider.to_owned(),
            env: env.to_owned(),
        })
    }

    /// Another live core works in the project.
    pub fn project_locked(pid: u32, path: &Path) -> Self {
        Self::new(
            codes::PROJECT_LOCKED,
            format!(
                "project is open in another Flecten process (pid {pid}); close it, or delete {} if that process is not Flecten",
                path.display()
            ),
        )
        .with_detail(ProjectLocked { pid, path: path.to_owned() })
    }

    /// An operating system failure on `path`, for example `Error::file("read", path, error)`.
    pub fn file(action: &str, path: &Path, error: io::Error) -> Self {
        let mut wrapped = Self::from(error);
        wrapped.message = format!("Cannot {action} {}: {}", path.display(), wrapped.message);
        wrapped
    }

    /// The HTTP status of a remote answer.
    pub fn with_status(mut self, status: u16) -> Self {
        self.more_mut().status = Some(status);
        self
    }

    pub fn with_retry(mut self, retry: Retry) -> Self {
        self.more_mut().retry = Some(retry);
        self
    }

    /// Facts for the wire or a log, as JSON.
    pub fn with_data(mut self, data: Value) -> Self {
        self.more_mut().data = Some(data);
        self
    }

    /// A typed payload that `detail::<T>()` gives back.
    pub fn with_detail<T: Any + Send + Sync>(mut self, detail: T) -> Self {
        self.more_mut().detail = Some(Arc::new(detail));
        self
    }

    pub fn with_source<E: StdError + Send + Sync + 'static>(mut self, source: E) -> Self {
        self.more_mut().source = Some(Arc::new(source));
        self
    }

    pub fn status(&self) -> Option<u16> {
        self.more.as_ref()?.status
    }

    pub fn retry(&self) -> Retry {
        self.more
            .as_ref()
            .and_then(|more| more.retry)
            .unwrap_or_default()
    }

    pub fn data(&self) -> Option<&Value> {
        self.more.as_ref()?.data.as_ref()
    }

    pub fn detail<T: Any>(&self) -> Option<&T> {
        self.more.as_ref()?.detail.as_ref()?.downcast_ref()
    }

    pub fn is_cancelled(&self) -> bool {
        self.code == codes::CANCELLED
    }

    /// The operating system failure behind this error, if there is one.
    pub fn io_error(&self) -> Option<&io::Error> {
        self.source()?.downcast_ref()
    }

    fn more_mut(&mut self) -> &mut More {
        self.more.get_or_insert_default()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(status) = self.status() {
            write!(f, " (status {status})")?;
        }
        if let Some(data) = self.data() {
            write!(f, " {data}")?;
        }
        match self.source() {
            Some(source) => write!(f, "; caused by {source:?}"),
            None => Ok(()),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        let source = self.more.as_ref()?.source.as_ref()?;
        Some(source.as_ref())
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        let code = match error.kind() {
            io::ErrorKind::NotFound => codes::NOT_FOUND,
            io::ErrorKind::AlreadyExists => codes::ALREADY_EXISTS,
            io::ErrorKind::PermissionDenied => codes::PERMISSION_DENIED,
            io::ErrorKind::TimedOut => codes::TIMEOUT,
            _ => codes::IO,
        };
        Self::new(code, error.to_string()).with_source(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::new(codes::INVALID_JSON, error.to_string()).with_source(error)
    }
}
