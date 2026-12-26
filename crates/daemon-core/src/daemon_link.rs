use std::path::{Path, PathBuf};
use std::time::Duration;

use fl_base::paths::{DAEMON_PROTOCOL_VERSION, DaemonRecord, read_daemon_record};
use fl_base::{Abort, BoxFuture, Error, Result, abortable};
use fl_ports::DaemonLink;
use serde_json::Value;

use crate::client::{DaemonClient, within};
use crate::command_check::command_timeout;
use crate::problem::PROTOCOL_MISMATCH;
use crate::schema::DaemonHello;

const PROBE_TIMEOUT: Duration = Duration::from_millis(1_500);

/// The daemon that serves a profile, for a runtime of it. The record is read at every call.
pub struct ProfileDaemon {
    profile: PathBuf,
}

impl ProfileDaemon {
    pub fn new(profile: PathBuf) -> Self {
        Self { profile }
    }
}

impl DaemonLink for ProfileDaemon {
    fn known(&self) -> bool {
        read_daemon_record(&self.profile).is_some()
    }

    fn call(
        &self,
        method: &'static str,
        path: String,
        body: Option<Value>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<Value>> {
        let record = read_daemon_record(&self.profile);
        let answer = async move {
            let record = record.ok_or_else(|| Error::invalid("The daemon is not running."))?;
            let client = DaemonClient::new(&record.url, &record.token);
            client.call(method, &path, body).await
        };
        abortable(Box::pin(answer), &signal)
    }

    fn command_timeout(&self, kind: &str, otherwise: Duration) -> Duration {
        command_timeout(kind, otherwise)
    }
}

/// The live daemon of a profile.
pub struct LocatedDaemon {
    pub record: DaemonRecord,
    pub client: DaemonClient,
    pub hello: DaemonHello,
}

/// The live daemon of a profile, or nothing when no record exists or nobody answers at its address. A
/// daemon that speaks another protocol version is an error, not an absence.
pub fn locate_daemon(profile: &Path) -> BoxFuture<'_, Result<Option<LocatedDaemon>>> {
    Box::pin(async move {
        let Some(record) = read_daemon_record(profile) else {
            return Ok(None);
        };
        let client = DaemonClient::new(&record.url, &record.token);
        let Ok(hello) = within(PROBE_TIMEOUT, client.hello()).await else {
            return Ok(None);
        };
        if hello.protocol_version != DAEMON_PROTOCOL_VERSION {
            let message = format!(
                "flectend {} speaks protocol {}, this client speaks {DAEMON_PROTOCOL_VERSION}",
                hello.version, hello.protocol_version
            );
            return Err(Error::new(PROTOCOL_MISMATCH, message).with_status(409));
        }
        Ok(Some(LocatedDaemon {
            record,
            client,
            hello,
        }))
    })
}
