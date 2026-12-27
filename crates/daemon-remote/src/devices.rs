//! Pairing codes, the cookies of paired devices and their open streams.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use fl_base::redact::{SecretGuard, register_secret};
use fl_base::{Error, Result, hash, time};
use fl_daemon_core::{DeviceConnection, ProblemCode, refuse};
use fl_proto_services::remote::{
    REMOTE_COOKIE, REMOTE_DEVICE_IDLE_MS, REMOTE_PAIRING_TTL_MS, RemoteDevice, RemoteDeviceKind,
    RemoteLink, RemotePairing, RemotePushSubscription, RemoteRoute, RemoteRouteStatus,
};

use crate::http::lock;
use crate::storage::{Device, Kind, Layout, Storage};

const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const DAY_MS: i64 = 86_400_000;
/// A live stream answers a ping every 30 seconds; one silent for longer shows nobody anything.
const SILENT: Duration = Duration::from_secs(40);

/// Whether the device may no longer sign in.
pub(crate) fn expired(device: &Device, now: i64) -> bool {
    now - time::parse_iso(&device.last_seen_at).unwrap_or_default() > REMOTE_DEVICE_IDLE_MS as i64
}

/// `Set-Cookie` of a device; an empty value removes it.
pub(crate) fn cookie(value: &str, secure: bool) -> String {
    let age = if value.is_empty() { 0 } else { 2_592_000 };
    let secure = if secure { "; Secure" } else { "" };
    format!("{REMOTE_COOKIE}={value}; HttpOnly; SameSite=Strict; Path=/; Max-Age={age}{secure}")
}

fn random_code() -> String {
    // 32 letters divide 256, so a byte picks each one with the same chance.
    hash::random_bytes::<12>()
        .iter()
        .map(|byte| char::from(ALPHABET[usize::from(*byte) % ALPHABET.len()]))
        .collect()
}

fn same_bytes(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len() && left.iter().zip(right).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

struct Code {
    code: String,
    expires: i64,
    _masked: SecretGuard,
}

struct Stream {
    id: u64,
    close: Arc<dyn Fn() + Send + Sync>,
    visible: bool,
    heard: Instant,
}

#[derive(Default)]
struct State {
    codes: Vec<Code>,
    /// Times of failed pairings of a peer, and until when it is blocked.
    failures: HashMap<String, (Vec<i64>, i64)>,
    streams: HashMap<String, Vec<Stream>>,
    next: u64,
    issued: HashMap<String, i64>,
    written: HashMap<String, i64>,
}

pub(crate) struct Devices {
    storage: Arc<Storage>,
    changed: Arc<dyn Fn() + Send + Sync>,
    state: Mutex<State>,
}

/// A device that just paired.
pub(crate) struct Paired {
    pub device: RemoteDevice,
    /// `<id>.<secret>`, the value of its cookie.
    pub value: String,
}

/// One open stream of a device; dropping it ends that.
pub(crate) struct DeviceStream {
    devices: Weak<Devices>,
    device: String,
    id: u64,
    activity: Arc<dyn Fn() + Send + Sync>,
}

impl DeviceConnection for DeviceStream {
    fn visible(&self, visible: bool) {
        if let Some(devices) = self.devices.upgrade()
            && let Some(streams) = lock(&devices.state).streams.get_mut(&self.device)
            && let Some(stream) = streams.iter_mut().find(|stream| stream.id == self.id)
        {
            stream.visible = visible;
        }
        if visible {
            (self.activity)();
        }
    }

    fn heard(&self) {
        if let Some(devices) = self.devices.upgrade()
            && let Some(streams) = lock(&devices.state).streams.get_mut(&self.device)
            && let Some(stream) = streams.iter_mut().find(|stream| stream.id == self.id)
        {
            stream.heard = Instant::now();
        }
    }
}

impl Drop for DeviceStream {
    fn drop(&mut self) {
        let Some(devices) = self.devices.upgrade() else {
            return;
        };
        let gone = {
            let mut state = lock(&devices.state);
            let Some(streams) = state.streams.get_mut(&self.device) else {
                return;
            };
            streams.retain(|stream| stream.id != self.id);
            let empty = streams.is_empty();
            if empty {
                state.streams.remove(&self.device);
            }
            empty
        };
        if gone {
            (devices.changed)();
        }
    }
}

impl Devices {
    pub(crate) fn new(storage: Arc<Storage>, changed: Arc<dyn Fn() + Send + Sync>) -> Arc<Self> {
        Arc::new(Self {
            storage,
            changed,
            state: Mutex::default(),
        })
    }

    pub(crate) fn describe(&self, device: &Device, current: Option<&str>) -> RemoteDevice {
        let kind = match (device.kind, device.layout) {
            (Some(Kind::Computer), _) => RemoteDeviceKind::Computer,
            (None, Some(Layout::Browser)) => RemoteDeviceKind::Browser,
            (None, _) => RemoteDeviceKind::Phone,
        };
        RemoteDevice {
            id: device.id.clone(),
            label: device.label.clone(),
            created_at: device.created_at.clone(),
            last_seen_at: device.last_seen_at.clone(),
            online: lock(&self.state).streams.contains_key(&device.id),
            push: device.push.is_some(),
            kind,
            current: (current == Some(device.id.as_str())).then_some(true),
        }
    }

    pub(crate) fn list(&self, current: Option<&str>) -> Vec<RemoteDevice> {
        self.storage
            .devices()
            .iter()
            .map(|device| self.describe(device, current))
            .collect()
    }

    /// A new code, shown as a link for every route that is on.
    pub(crate) fn pairing(&self, routes: &[RemoteRoute]) -> Result<RemotePairing> {
        if !self.storage.config().enabled {
            return Err(refuse(
                409,
                ProblemCode::RemoteDisabled,
                "remote control is disabled",
            ));
        }
        let code = random_code();
        let expires = time::now_ms() + REMOTE_PAIRING_TTL_MS as i64;
        let mut state = lock(&self.state);
        while state.codes.len() >= 5 {
            state.codes.remove(0);
        }
        state.codes.push(Code {
            _masked: register_secret(&code),
            code: code.clone(),
            expires,
        });
        let links = routes
            .iter()
            .filter(|route| route.status == RemoteRouteStatus::On)
            .filter_map(|route| {
                Some(RemoteLink {
                    route: route.kind,
                    url: format!("{}/pair#code={code}", route.url.as_ref()?),
                })
            })
            .collect();
        Ok(RemotePairing {
            code,
            expires_at: time::iso(expires),
            links,
        })
    }

    fn redeem(&self, peer: &str, input: &str, now: i64) -> Result<()> {
        let code = input.replace([' ', '-'], "").to_uppercase();
        let blocked = || {
            refuse(
                429,
                ProblemCode::PairRateLimited,
                "too many failed attempts",
            )
        };
        let mut state = lock(&self.state);
        if state
            .failures
            .get(peer)
            .is_some_and(|(_, until)| *until > now)
        {
            return Err(blocked());
        }
        let live = state
            .codes
            .iter()
            .position(|live| live.code == code && live.expires > now);
        if let Some(at) = live {
            state.codes.remove(at);
            return Ok(());
        }
        let (times, until) = state.failures.entry(peer.to_owned()).or_default();
        times.retain(|time| now - time < 60_000);
        times.push(now);
        if times.len() > 10 {
            *until = now + 60_000;
            return Err(blocked());
        }
        Err(refuse(
            401,
            ProblemCode::InvalidPairing,
            "invalid or expired pairing code",
        ))
    }

    pub(crate) async fn pair(
        &self,
        peer: &str,
        code: &str,
        label: Option<String>,
        layout: Option<Layout>,
        kind: Option<Kind>,
    ) -> Result<Paired> {
        let now = time::now_ms();
        self.redeem(peer, code, now)?;
        let id = format!("dev_{}", hash::hex(&hash::random_bytes::<8>()));
        let secret = base64::Engine::encode(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
            hash::random_bytes::<32>(),
        );
        self.storage.protect(&secret);
        let created = time::iso(now);
        let device = Device {
            id: id.clone(),
            label: label.unwrap_or_else(|| "Phone".into()),
            created_at: created.clone(),
            last_seen_at: created,
            layout: Some(layout.unwrap_or(Layout::Phone)),
            kind,
            secret_hash: hash::sha256_hex(secret.as_bytes()),
            shared: None,
            push: None,
        };
        self.storage.add_device(device.clone());
        lock(&self.state).written.insert(id.clone(), now);
        self.storage.save_devices().await?;
        (self.changed)();
        Ok(Paired {
            device: self.describe(&device, Some(&id)),
            value: format!("{id}.{secret}"),
        })
    }

    /// The device of the cookie header, and a cookie that renews its session once a day.
    pub(crate) async fn authenticate(
        &self,
        cookies: Option<&str>,
        secure: bool,
    ) -> Result<(Device, Option<String>)> {
        let prefix = format!("{REMOTE_COOKIE}=");
        let value = cookies
            .into_iter()
            .flat_map(|header| header.split(';'))
            .find_map(|part| part.trim().strip_prefix(&prefix))
            .unwrap_or_default();
        let (id, secret) = value.split_once('.').unwrap_or_default();
        let now = time::now_ms();
        let unknown = || -> Error {
            refuse(
                401,
                ProblemCode::Unauthenticated,
                "a valid device cookie is required",
            )
        };
        let mut device = self.storage.device(id).ok_or_else(unknown)?;
        let seen = time::parse_iso(&device.last_seen_at).unwrap_or_default();
        let hashed = hash::sha256_hex(secret.as_bytes());
        if expired(&device, now)
            || !same_bytes(
                hashed.as_bytes(),
                device.secret_hash.to_ascii_lowercase().as_bytes(),
            )
        {
            return Err(unknown());
        }
        self.storage.protect(secret);
        device.last_seen_at = time::iso(now);
        self.storage.update_device(id, |stored| {
            stored.last_seen_at = device.last_seen_at.clone()
        });
        let (write, renew) = {
            let mut state = lock(&self.state);
            let written = *state.written.entry(id.to_owned()).or_insert(seen);
            let write = now - written >= 60_000;
            if write {
                state.written.insert(id.to_owned(), now);
            }
            let created = time::parse_iso(&device.created_at).unwrap_or_default();
            let renew = now - state.issued.get(id).copied().unwrap_or(created) > DAY_MS;
            if renew {
                state.issued.insert(id.to_owned(), now);
            }
            (write, renew)
        };
        if write {
            self.storage.save_devices().await?;
            (self.changed)();
        }
        Ok((device, renew.then(|| cookie(value, secure))))
    }

    /// Sets or removes where notifications for a device go.
    pub(crate) async fn push(
        &self,
        id: &str,
        subscription: Option<RemotePushSubscription>,
    ) -> Result<()> {
        if let Some(subscription) = &subscription {
            self.storage.protect(&subscription.endpoint);
            self.storage.protect(&subscription.keys.auth);
        }
        self.storage
            .update_device(id, |device| device.push = subscription);
        self.storage.save_devices().await?;
        (self.changed)();
        Ok(())
    }

    /// Registers a stream; `close` ends it when the device is revoked.
    pub(crate) fn connect(
        self: &Arc<Self>,
        device: &str,
        close: Box<dyn Fn() + Send + Sync>,
        activity: Arc<dyn Fn() + Send + Sync>,
    ) -> Box<dyn DeviceConnection> {
        let (id, first) = {
            let mut state = lock(&self.state);
            state.next += 1;
            let id = state.next;
            let streams = state.streams.entry(device.to_owned()).or_default();
            streams.push(Stream {
                id,
                close: close.into(),
                visible: false,
                heard: Instant::now(),
            });
            (id, streams.len() == 1)
        };
        if first {
            (self.changed)();
        }
        // The upgrade of a connection takes a moment, and the device may have been removed in it.
        if self.storage.device(device).is_none() {
            self.disconnect(device);
        }
        Box::new(DeviceStream {
            devices: Arc::downgrade(self),
            device: device.to_owned(),
            id,
            activity,
        })
    }

    pub(crate) fn visible(&self, id: &str) -> bool {
        lock(&self.state).streams.get(id).is_some_and(|streams| {
            streams
                .iter()
                .any(|stream| stream.visible && stream.heard.elapsed() < SILENT)
        })
    }

    fn disconnect(&self, id: &str) {
        // Closing calls back into the daemon, so nothing is held meanwhile.
        let streams = lock(&self.state).streams.remove(id).unwrap_or_default();
        for stream in &streams {
            (stream.close)();
        }
        if !streams.is_empty() {
            (self.changed)();
        }
    }

    pub(crate) async fn revoke(&self, id: &str) -> Result<()> {
        self.storage.remove_device(id);
        self.disconnect(id);
        {
            let mut state = lock(&self.state);
            state.issued.remove(id);
            state.written.remove(id);
        }
        self.storage.save_devices().await?;
        (self.changed)();
        Ok(())
    }

    /// Forgets the codes and closes every stream.
    pub(crate) fn close(&self) {
        let ids: Vec<String> = {
            let mut state = lock(&self.state);
            state.codes.clear();
            state.streams.keys().cloned().collect()
        };
        for id in ids {
            self.disconnect(&id);
        }
    }
}
