//! Why a server does not work, decided from typed errors.

use fl_base::redact::Redactor;
use fl_base::strings::trim;
use fl_base::{Code, Error, codes, utf16};
use fl_config::McpServerConfig;
use fl_proto::mcp::{McpProblem, McpProblemKind as Kind};

/// A server, its connection or its sign-in failed; `mcp_problem` says how.
pub const MCP_FAILED: Code = Code::new("mcp_failed");
const MAX_DETAIL: usize = 4000;
const MAX_STDERR_TAIL: usize = 2000;

/// What an error of this crate means. It travels as the detail of the error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The program of a local server is not on this computer.
    RuntimeMissing,
    Unauthorized,
    /// The sign-in does not cover the call; the scope is the one the server asked for.
    InsufficientScope(Option<String>),
    /// Registering with the sign-in service failed, so a client id has to be entered.
    Registration,
    Unreachable,
    /// The connection is gone: the process ended, or the server forgot the session.
    Closed,
    /// The answer was no MCP message.
    NotMcp,
}

impl Failure {
    pub fn error(self, message: impl Into<String>) -> Error {
        Error::new(MCP_FAILED, message).with_detail(self)
    }

    pub fn of(error: &Error) -> Option<&Self> {
        error.detail()
    }
}

/// Whether a timer may try again. Only the person can fix the rest, and asking again would repeat
/// the same answer.
pub(crate) fn mcp_retries(kind: Kind) -> bool {
    !matches!(
        kind,
        Kind::SignIn
            | Kind::KeyRejected
            | Kind::ClientId
            | Kind::RuntimeMissing
            | Kind::InvalidConfig
            | Kind::NotMcp
    )
}

/// The problem of a saved server whose settings do not pass the schema; it is never connected.
pub fn invalid_config_problem(error: &Error) -> McpProblem {
    let detail = Redactor::new(&[]).text(&error.message).into_owned();
    McpProblem {
        kind: Kind::InvalidConfig,
        detail: utf16::head(&detail, MAX_DETAIL).to_owned(),
        command: None,
        status: None,
    }
}

/// What to show for `error`; `stderr` is what a local server wrote last.
pub fn mcp_problem(error: &Error, config: &McpServerConfig, stderr: Option<&str>) -> McpProblem {
    let (stderr, values) = match config {
        McpServerConfig::Http(http) => ("", http.headers.values().cloned().collect::<Vec<_>>()),
        McpServerConfig::Stdio(stdio) => {
            let tail = utf16::tail(trim(stderr.unwrap_or_default()), MAX_STDERR_TAIL);
            (tail, stdio.env.values().cloned().collect())
        }
    };
    let detail = if stderr.is_empty() {
        error.message.clone()
    } else {
        // A long message must not push the process's own words out.
        let message = utf16::head(&error.message, MAX_DETAIL - MAX_STDERR_TAIL - 1);
        format!("{message}\n{stderr}")
    };
    let detail = Redactor::new(&values).text(&detail).into_owned();
    let kind = kind(error, config);
    McpProblem {
        kind,
        detail: utf16::head(&detail, MAX_DETAIL).to_owned(),
        command: match config {
            McpServerConfig::Stdio(stdio) if kind == Kind::RuntimeMissing => {
                Some(stdio.command.clone())
            }
            _ => None,
        },
        status: error.status().map(i64::from),
    }
}

fn kind(error: &Error, config: &McpServerConfig) -> Kind {
    let keyed = matches!(config, McpServerConfig::Http(http)
        if http.headers.keys().any(|name| name.eq_ignore_ascii_case("authorization")));
    let failure = Failure::of(error);
    match (failure, error.status()) {
        (Some(Failure::RuntimeMissing), _) if !config.is_http() => Kind::RuntimeMissing,
        (Some(Failure::InsufficientScope(_)), _) => Kind::SignIn,
        (Some(Failure::Unauthorized), _) | (_, Some(401)) if keyed => Kind::KeyRejected,
        (Some(Failure::Unauthorized), _) | (_, Some(401)) => Kind::SignIn,
        (_, Some(403)) => Kind::KeyRejected,
        // Some services answer a badly formed key with 400.
        (_, Some(400)) if keyed => Kind::KeyRejected,
        (Some(Failure::Registration), _) => Kind::ClientId,
        (Some(Failure::Unreachable), _) => Kind::Unreachable,
        _ if error.code == codes::TIMEOUT => Kind::Timeout,
        (Some(Failure::Closed), _) if !config.is_http() => Kind::Exited,
        (Some(Failure::NotMcp), _) | (_, Some(400 | 404 | 405 | 406 | 415)) => Kind::NotMcp,
        _ => Kind::Other,
    }
}
