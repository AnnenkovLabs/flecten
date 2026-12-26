//! Contract of remote control: the daemon's listener, the desktop bridge and the browser client.

use fl_proto::check::{ensure, join, len, opt_len, url};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

pub const REMOTE_DEFAULT_PORT: u16 = 4318;
pub const REMOTE_PAIRING_TTL_MS: u64 = 5 * 60_000;
pub const REMOTE_DEVICE_IDLE_MS: u64 = 30 * 24 * 60 * 60_000;
pub const REMOTE_UPLOAD_MAX_BYTES: u64 = 25 * 1024 * 1024;
pub const REMOTE_COOKIE: &str = "flecten_device";

str_enum!(RemoteRouteKind {
    Lan = "lan", Tailscale = "tailscale", CloudflareQuick = "cloudflare-quick",
    CloudflareNamed = "cloudflare-named",
});
str_enum!(RemoteRouteStatus {
    Off = "off", Starting = "starting", On = "on", Unavailable = "unavailable", Error = "error",
});
str_enum!(RemoteRouteDetail {
    NotInstalled = "not_installed", NotLoggedIn = "not_logged_in", PortInUse = "port_in_use",
    TokenMissing = "token_missing", TokenInvalid = "token_invalid", Exited = "exited",
    Downloading = "downloading", DownloadFailed = "download_failed",
});
str_enum!(
    /// `computer` is one linked to a server, as opposed to a phone or a browser.
    RemoteDeviceKind { Phone = "phone", Browser = "browser", Computer = "computer" }
);
str_enum!(CloudflareMode { Off = "off", Quick = "quick", Named = "named" });
str_enum!(RemotePushKind {
    Approval = "approval", Question = "question", Done = "done", Failed = "failed",
    Message = "message", Notify = "notify",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteRoute {
    pub kind: RemoteRouteKind,
    pub status: RemoteRouteStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<RemoteRouteDetail>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDevice {
    pub id: String,
    pub label: String,
    pub created_at: String,
    pub last_seen_at: String,
    pub online: bool,
    pub push: bool,
    pub kind: RemoteDeviceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteState {
    pub enabled: bool,
    pub port: u16,
    pub lan: bool,
    pub keep_awake: bool,
    pub background: bool,
    pub routes: Vec<RemoteRoute>,
    pub devices: Vec<RemoteDevice>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloudflarePatch {
    pub mode: CloudflareMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
}

/// Only the settings to change.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RemoteSettingsPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lan: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_awake: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tailscale: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloudflare: Option<CloudflarePatch>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteLink {
    pub route: RemoteRouteKind,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePairing {
    pub code: String,
    pub expires_at: String,
    pub links: Vec<RemoteLink>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDaemon {
    pub version: String,
    pub protocol_version: i64,
    pub epoch: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSession {
    pub device: RemoteDevice,
    pub daemon: RemoteDaemon,
    #[serde(deserialize_with = "Option::deserialize")]
    pub vapid_public_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteProject {
    pub path: String,
    pub name: String,
    pub projectless: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemotePushPayload {
    pub kind: RemotePushKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub chat: String,
    pub project: String,
    pub url: String,
    /// Set when the notification may answer this approval itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
}

/// What the actions of an approval notification post to `/api/answer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RemoteAnswer {
    /// The added computer the chat is on; absent for this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
    pub project: String,
    pub session_id: String,
    pub approval_id: String,
    pub allow: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemotePushKeys {
    pub p256dh: String,
    pub auth: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemotePushSubscription {
    pub endpoint: String,
    pub keys: RemotePushKeys,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteVisibility {
    pub visible: bool,
}

/// A frame the browser sends on a workspace socket; the daemon consumes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteVisibilityFrame {
    pub remote: RemoteVisibility,
}

fn checked_url(text: &str, path: &str) -> Result<(), Issue> {
    url(&mut text.to_owned(), path, "url").map(drop)
}

impl Validate for RemoteRoute {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.url
            .as_deref()
            .map_or(Ok(()), |text| checked_url(text, path))
    }
}

impl Validate for RemoteDevice {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 64, path, "id")?;
        len(&self.label, 1, 80, path, "label")
    }
}

impl Validate for RemoteState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(self.port > 0, path, "port", "Expected a port")?;
        self.routes.validate(&join(path, "routes"))?;
        self.devices.validate(&join(path, "devices"))
    }
}

impl Validate for RemoteSettingsPatch {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let Some(cloudflare) = &self.cloudflare else {
            return Ok(());
        };
        let at = join(path, "cloudflare");
        opt_len(&cloudflare.token, 1, 4096, &at, "token")?;
        opt_len(&cloudflare.hostname, 1, 253, &at, "hostname")
    }
}

impl Validate for RemotePairing {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.code, 12, 12, path, "code")?;
        self.links
            .iter()
            .try_for_each(|link| checked_url(&link.url, path))
    }
}

impl Validate for RemoteSession {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.device.validate(&join(path, "device"))
    }
}

impl Validate for RemotePushPayload {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.text, 0, 200, path, "text")?;
        len(&self.chat, 0, 120, path, "chat")?;
        len(&self.project, 0, 120, path, "project")?;
        opt_len(&self.approval, 0, 128, path, "approval")
    }
}

impl Validate for RemoteAnswer {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.computer, 0, 64, path, "computer")?;
        len(&self.project, 1, 4096, path, "project")?;
        len(&self.session_id, 1, 128, path, "sessionId")?;
        len(&self.approval_id, 1, 128, path, "approvalId")
    }
}

impl Validate for RemotePushSubscription {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        checked_url(&self.endpoint, path)?;
        len(&self.keys.p256dh, 1, usize::MAX, path, "keys.p256dh")?;
        len(&self.keys.auth, 1, usize::MAX, path, "keys.auth")
    }
}

impl Validate for RemoteVisibilityFrame {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

parsed!(
    RemoteRoute,
    RemoteDevice,
    RemoteState,
    RemoteSettingsPatch,
    RemotePairing,
    RemoteSession,
    RemotePushPayload,
    RemoteAnswer,
    RemotePushSubscription,
    RemoteVisibilityFrame,
);
