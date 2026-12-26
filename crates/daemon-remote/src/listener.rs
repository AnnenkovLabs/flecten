//! The listener for paired devices: origin, pairing, cookies and size limits.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request};
use axum::http::{Method, header};
use axum::response::Response;
use fl_base::Result;
use fl_computers::{CHUNK, Computers, Presence, ProofDevice, ProofRequest, Prover};
use fl_daemon_core::{
    DaemonHello, FetchHandler, MAX_COMMAND_BYTES, ProblemCode, WorkspaceContext, allow, body,
    header as request_header, json, path as clean_path, problem_of, refuse,
};
use fl_proto::Validate;
use fl_proto::check::some;
use fl_proto_services::remote::{REMOTE_UPLOAD_MAX_BYTES, RemoteProject};
use serde::Deserialize;
use serde_json::json;

use crate::devices::{Devices, cookie};
use crate::files;
use crate::github::{GitHubHook, receive_webhook};
use crate::http::{invalid_remote, set_cookie};
use crate::notifications::Notifications;
use crate::server::hub::LinkHub;
use crate::share::Share;
use crate::storage::{Device, Kind, Layout, Storage};

/// What the listener needs from the daemon around it.
#[derive(Clone)]
pub(crate) struct Listener {
    pub context: WorkspaceContext,
    pub hello: Arc<dyn Fn() -> DaemonHello + Send + Sync>,
    pub stopping: Arc<dyn Fn() -> bool + Send + Sync>,
    pub activity: Arc<dyn Fn(&'static str) + Send + Sync>,
    pub storage: Arc<Storage>,
    pub devices: Arc<Devices>,
    pub presence: Arc<Presence>,
    pub notifications: Arc<Notifications>,
    /// The added computers, which a phone or a browser reaches through this one.
    pub computers: Arc<dyn Fn() -> Option<Arc<Computers>> + Send + Sync>,
    pub ui_dir: Option<PathBuf>,
    /// Present only in server mode: the one place a computer's link arrives.
    pub link: Option<Arc<LinkHub>>,
    /// Present only in server mode: where GitHub sends webhooks.
    pub github: Option<Arc<dyn GitHubHook>>,
    pub prover: Arc<Prover>,
    pub share: Arc<Share>,
}

/// The device behind a request, after its cookie was checked.
pub(crate) struct Authorized {
    pub device: Device,
    pub secure: bool,
    pub renew: Option<String>,
}

#[derive(Deserialize)]
struct Pair {
    #[serde(default, deserialize_with = "some")]
    layout: Option<Layout>,
    code: String,
    #[serde(default, deserialize_with = "some")]
    kind: Option<Kind>,
    #[serde(default, deserialize_with = "some")]
    label: Option<String>,
}

fn is_loopback(peer: IpAddr) -> bool {
    peer.to_canonical().is_loopback()
}

/// Refuses a change or a socket from another origin, and any request that names no host; says whether
/// the client reached us over TLS.
pub(crate) fn check_origin(request: &Request, peer: IpAddr) -> Result<bool> {
    let local = is_loopback(peer);
    let forwarded = local
        .then(|| request_header(request, "x-forwarded-host"))
        .flatten();
    let host = forwarded.or_else(|| request_header(request, "host"));
    let socket = request_header(request, "upgrade")
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
    if host.is_none() || request.method() != Method::GET || socket {
        let origin = request_header(request, "origin")
            .and_then(|origin| url::Url::parse(&origin).ok())
            .and_then(|url| {
                let name = url.host_str()?.to_owned();
                Some(
                    url.port()
                        .map_or(name.clone(), |port| format!("{name}:{port}")),
                )
            });
        if origin.is_none() || origin != host {
            return Err(refuse(
                403,
                ProblemCode::OriginForbidden,
                "expected a matching origin",
            ));
        }
    }
    let proto = request_header(request, "x-forwarded-proto");
    Ok(local && proto.as_deref() == Some("https"))
}

/// The folders a paired device may open: the Lines home, the saved ones and the scratch folder.
pub(crate) fn projects(listener: &Listener, home: Option<&str>) -> Result<Vec<RemoteProject>> {
    let profile = &listener.storage.profile;
    let index = fl_base::paths::read_project_index(profile)?;
    let mut projects = Vec::new();
    if let Some(home) = home {
        projects.push(RemoteProject {
            path: home.to_owned(),
            name: "Lines".into(),
            projectless: false,
        });
    }
    for project in index.projects {
        let path = project.path.to_string_lossy().into_owned();
        if home != Some(path.as_str()) {
            projects.push(RemoteProject {
                path,
                name: project.name,
                projectless: false,
            });
        }
    }
    projects.push(RemoteProject {
        path: profile.join("projectless").to_string_lossy().into_owned(),
        name: String::new(),
        projectless: true,
    });
    Ok(projects)
}

impl Listener {
    async fn pair(&self, request: Request, peer: IpAddr, secure: bool) -> Result<Response> {
        let pair: Pair =
            fl_base::json::from_value(body(request).await?).map_err(|_| invalid_remote())?;
        let long = pair
            .label
            .as_ref()
            .is_some_and(|label| !(1..=80).contains(&label.chars().count()));
        if long {
            return Err(invalid_remote());
        }
        let paired = self
            .devices
            .pair(
                &peer.to_string(),
                &pair.code,
                pair.label,
                pair.layout,
                pair.kind,
            )
            .await?;
        let mut response = json(200, &json!({ "device": paired.device }));
        set_cookie(&mut response, &cookie(&paired.value, secure));
        Ok(response)
    }

    /// Asked before the other computer sends its secret here, so there is no cookie yet.
    async fn proof(&self, request: Request, peer: IpAddr) -> Result<Response> {
        let mut input: ProofRequest =
            fl_base::json::from_value(body(request).await?).map_err(|_| invalid_remote())?;
        input.validate("").map_err(|_| invalid_remote())?;
        let devices = self.storage.devices();
        let known: Vec<ProofDevice<'_>> = devices
            .iter()
            .map(|device| ProofDevice {
                id: &device.id,
                secret_hash: &device.secret_hash,
            })
            .collect();
        let proof = self.prover.answer(&known, &peer.to_string(), &input)?;
        Ok(json(200, &json!({ "proof": proof })))
    }

    async fn answer(&self, request: Request, renew: &mut Option<String>) -> Result<Response> {
        let peer = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map_or(IpAddr::from([0, 0, 0, 0]), |info| info.0.ip());
        let path = clean_path(&request)?;
        // GitHub sends no cookie and no Origin: the signature is its credential.
        if let Some(hook) = &self.github
            && path == "/api/github/webhook"
        {
            return receive_webhook(request, hook.as_ref()).await;
        }
        let secure = check_origin(&request, peer)?;
        if !path.starts_with("/api/") {
            allow(&request, &["GET"])?;
            return Ok(files::ui(&path, self.ui_dir.as_deref()).await);
        }
        if (self.stopping)() {
            return Err(refuse(503, ProblemCode::ShuttingDown, "daemon is stopping"));
        }
        if path == "/api/pair" && request.method() == Method::POST {
            return self.pair(request, peer, secure).await;
        }
        if path == "/api/proof" && request.method() == Method::POST {
            return self.proof(request, peer).await;
        }
        let cookies = request_header(&request, header::COOKIE.as_str());
        let (device, renewed) = self
            .devices
            .authenticate(cookies.as_deref(), secure)
            .await?;
        renew.clone_from(&renewed);
        let parts: Vec<&str> = path.split('/').collect();
        let part = |at: usize| parts.get(at).copied();
        let limit = match part(2) {
            Some("workspaces") if part(4) == Some("uploads") => REMOTE_UPLOAD_MAX_BYTES,
            Some("computer") => CHUNK as u64,
            _ => MAX_COMMAND_BYTES as u64,
        };
        let length = request_header(&request, "content-length")
            .and_then(|length| length.parse::<u64>().ok());
        if length.is_some_and(|length| length > limit) {
            return Err(refuse(
                413,
                ProblemCode::TooLarge,
                "request exceeds size limit",
            ));
        }
        let auth = Authorized {
            device,
            secure,
            renew: renewed,
        };
        self.api(request, &parts, auth).await
    }

    /// The handler of the listener.
    pub(crate) fn handler(self) -> FetchHandler {
        let listener = Arc::new(self);
        Arc::new(move |request| {
            let listener = Arc::clone(&listener);
            Box::pin(async move {
                let mut renew = None;
                let mut response = listener
                    .answer(request, &mut renew)
                    .await
                    .unwrap_or_else(|error| problem_of(&error));
                if let Some(renew) = renew
                    && !response.headers().contains_key(header::SET_COOKIE)
                {
                    set_cookie(&mut response, &renew);
                }
                response
            })
        })
    }
}
