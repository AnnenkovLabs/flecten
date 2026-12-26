//! Finding which way to a computer answers.

use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_proto_services::computers::ComputerErrorCode;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use reqwest::Response;

use crate::http;
use crate::pairing::{PEER_TIMEOUT, device_headers, unreachable};
use crate::proof::proves;
use crate::routes::Way;
use crate::ssh::{SshEnv, SshRequest, SshTunnel, open_tunnel, prepare_ssh};
use crate::store::SavedRoute;
use crate::util::refusal;

const PREPARE: Duration = Duration::from_secs(2 * 60);
const STAGGER: Duration = Duration::from_millis(300);

/// Saves the new route of a computer whose daemon moved.
pub(crate) type Moved = std::sync::Arc<dyn Fn(SavedRoute) -> BoxFuture<'static, ()> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct ReachOptions {
    pub(crate) env: SshEnv,
    pub(crate) moved: Moved,
}

/// The address of a computer that answered, with what it answered to `/api/session`.
pub(crate) struct Answer {
    pub(crate) way: Way,
    pub(crate) origin: String,
    pub(crate) probe: Response,
    pub(crate) tunnel: Option<SshTunnel>,
}

pub(crate) async fn probe_peer(
    origin: &str,
    secret: &str,
    signal: &Abort,
    path: &str,
) -> Result<Response> {
    let mut request = http::client()?.get(format!("{origin}{path}"));
    for (name, value) in device_headers(origin, secret) {
        request = request.header(name, value);
    }
    http::send(request, &signal.with_timeout(PEER_TIMEOUT))
        .await
        .map_err(|failed| unreachable(&failed, "The computer cannot be reached."))
}

fn origin_of(url: &str) -> String {
    url::Url::parse(url)
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_else(|_| url.to_owned())
}

/// Over SSH the tunnel lives as long as the answer, and a daemon that moved or stopped is found
/// again once.
async fn reach(way: Way, secret: &str, signal: &Abort, options: &ReachOptions) -> Result<Answer> {
    let (host, port) = match &way.route {
        SavedRoute::Link { url } => {
            let origin = url.clone();
            let probe = probe_peer(&origin, secret, signal, "/api/session").await?;
            return Ok(Answer {
                way,
                origin,
                probe,
                tunnel: None,
            });
        }
        SavedRoute::Ssh { host, port } => (host.clone(), *port),
    };
    let through = async |port: u16, tunnel: SshTunnel| {
        let origin = origin_of(&tunnel.url);
        let probe = probe_peer(&origin, secret, signal, "/api/session").await?;
        Ok::<_, fl_base::Error>((origin, probe, tunnel, port))
    };
    // A tunnel that does not open at all says why, and SSH setup would not say more.
    let first = open_tunnel(&host, port, &options.env, signal).await?;
    let found = match through(port, first).await {
        Ok(found) => found,
        Err(_) => {
            let ready = prepare_ssh(SshRequest {
                host: host.clone(),
                install: false,
                pair: false,
                step: Box::new(|_| {}),
                signal: signal.with_timeout(PREPARE),
                env: options.env.clone(),
            })
            .await?;
            if ready.port != port {
                (options.moved)(SavedRoute::Ssh {
                    host: host.clone(),
                    port: ready.port,
                })
                .await;
            }
            let tunnel = open_tunnel(&host, ready.port, &options.env, signal).await?;
            through(ready.port, tunnel).await?
        }
    };
    let (origin, probe, tunnel, _) = found;
    Ok(Answer {
        way,
        origin,
        probe,
        tunnel: Some(tunnel),
    })
}

/// Tries the ways in the given order, a short moment apart, and takes the first that answers the
/// authenticated probe; the rest are dropped. When none does, the answer or the error of the
/// person's own route tells why.
pub(crate) async fn reach_any(
    list: Vec<Way>,
    secret: &str,
    signal: &Abort,
    options: &ReachOptions,
) -> Result<Answer> {
    let mut attempts: FuturesUnordered<_> = list
        .into_iter()
        .enumerate()
        .map(|(index, way)| {
            let learned = way.learned;
            let attempt = async move {
                signal
                    .sleep(STAGGER * u32::try_from(index).unwrap_or(u32::MAX))
                    .await?;
                if way.learned
                    && let SavedRoute::Link { url } = &way.route
                    && !proves(url, secret, signal).await?
                {
                    return Err(refusal(
                        ComputerErrorCode::Unreachable,
                        "Another computer answers at this address.",
                    ));
                }
                reach(way, secret, signal, options).await
            };
            async move { (learned, attempt.await) }
        })
        .collect();
    let mut answered = None;
    let mut own = None;
    let mut any = None;
    while let Some((learned, result)) = attempts.next().await {
        match result {
            Ok(answer) if answer.probe.status().is_success() => return Ok(answer),
            Ok(answer) => {
                let status = answer.probe.status().as_u16();
                let error = refusal(
                    ComputerErrorCode::Unreachable,
                    format!("The computer answered {status}."),
                );
                if learned {
                    any.get_or_insert(error);
                } else {
                    answered = Some(answer);
                    own = Some(error);
                }
            }
            Err(error) if !learned => own = Some(error),
            Err(error) => {
                any.get_or_insert(error);
            }
        }
    }
    if let Some(answer) = answered {
        return Ok(answer);
    }
    Err(own.or(any).unwrap_or_else(|| {
        refusal(
            ComputerErrorCode::Unreachable,
            "The computer cannot be reached.",
        )
    }))
}
