//! Adds computers, by pairing link or over SSH, and sets Flecten up on an SSH one again.

use std::sync::Arc;
use std::time::Duration;

use fl_base::hash::{hex, random_bytes};
use fl_base::{Abort, Result};
use fl_daemon_core::wire;
use fl_proto_services::computers::{ComputerErrorCode, ComputerStatus};

use crate::computers::Computers;
use crate::connection::Connection;
use crate::pairing::{Device, Taken, pair_at, peer_address};
use crate::ssh::{SshReady, SshRequest, open_tunnel, prepare_ssh};
use crate::store::{SavedComputer, SavedRoute};
use crate::util::{command_refused, head, lock, refusal};

const SSH: Duration = Duration::from_secs(590);

/// Takes a host back from the list of those being added.
struct Adding<'a>(&'a Computers, &'a str);

impl Drop for Adding<'_> {
    fn drop(&mut self) {
        lock(&self.0.adding).retain(|host| host != self.1);
    }
}

impl Computers {
    pub(crate) async fn pair(&self, url: &str, typed: Option<String>) -> Result<Arc<Connection>> {
        let address = peer_address(url)?;
        let code = address
            .code
            .filter(|code| !code.is_empty())
            .or(typed)
            .filter(|code| !code.is_empty())
            .ok_or_else(|| refusal(ComputerErrorCode::BadCode, "Enter the pairing code."))?;
        let device = pair_at(&address.origin, &code, &self.taken(), &self.stop).await?;
        let route = SavedRoute::Link {
            url: address.origin,
        };
        self.save_new(route, &address.host, device).await
    }

    pub(crate) async fn ssh(&self, host: &str, install: bool) -> Result<Arc<Connection>> {
        let listed = self.hub.connections().iter().any(|connection| {
            matches!(&connection.state().saved.route, SavedRoute::Ssh { host: known, .. } if known == host)
        });
        let guard = {
            let mut adding = lock(&self.adding);
            if listed || adding.iter().any(|known| known == host) {
                return Err(refusal(
                    ComputerErrorCode::Known,
                    "This computer is already in the list.",
                ));
            }
            adding.push(host.to_owned());
            Adding(self, host)
        };
        let signal = self.stop.with_timeout(SSH);
        let ready = self.prepare(host, install, true, &signal).await?;
        let code = ready.code.ok_or_else(|| {
            refusal(
                ComputerErrorCode::SshStart,
                "The computer gave no pairing code.",
            )
        })?;
        // The tunnel used for pairing; the connection opens its own.
        let tunnel = open_tunnel(host, ready.port, &self.hub.options.env, &signal).await?;
        let origin = tunnel.url.clone();
        let device = pair_at(&origin, &code, &self.taken(), &signal).await;
        drop(tunnel);
        let route = SavedRoute::Ssh {
            host: host.to_owned(),
            port: ready.port,
        };
        let name = host.rsplit('@').next().unwrap_or(host);
        let added = self.save_new(route, name, device?).await;
        drop(guard);
        added
    }

    pub(crate) async fn update(&self, connection: &Arc<Connection>) -> Result<()> {
        let route = connection.state().saved.route.clone();
        let SavedRoute::Ssh { host, port } = route else {
            return Err(command_refused(
                "Only an SSH computer is updated from here.",
            ));
        };
        let signal = self.stop.with_timeout(SSH);
        let ready = self.prepare(&host, true, false, &signal).await?;
        if ready.port != port {
            let route = SavedRoute::Ssh {
                host,
                port: ready.port,
            };
            connection.update(|saved| saved.route = route).await;
        }
        connection.retry();
        Ok(())
    }

    fn taken(&self) -> Taken {
        let others = self
            .hub
            .connections()
            .iter()
            .filter(|connection| connection.status() == ComputerStatus::Online)
            .map(|connection| connection.state().peer_epoch.clone())
            .collect();
        Taken {
            own: self.hub.options.epoch.clone(),
            others,
        }
    }

    async fn prepare(
        &self,
        host: &str,
        install: bool,
        pair: bool,
        signal: &Abort,
    ) -> Result<SshReady> {
        let announce = Arc::clone(&self.hub.options.announce);
        let named = host.to_owned();
        prepare_ssh(SshRequest {
            host: host.to_owned(),
            install,
            pair,
            step: Box::new(move |step| announce(wire::computers_step(&named, step))),
            signal: signal.clone(),
            env: self.hub.options.env.clone(),
        })
        .await
    }

    /// A name the person typed for SSH stays; a link only has an address, so the computer names
    /// itself.
    async fn save_new(
        &self,
        route: SavedRoute,
        name: &str,
        device: Device,
    ) -> Result<Arc<Connection>> {
        let named = matches!(route, SavedRoute::Ssh { .. });
        let saved = SavedComputer {
            id: format!("pc_{}", hex(&random_bytes::<8>())),
            name: head(name, 80),
            named,
            route,
            device_id: device.device_id,
            version: None,
            platform: None,
            last_seen_at: None,
            addresses: None,
            macs: None,
            features: None,
            models: None,
            last: None,
        };
        self.add(saved, device.secret).await
    }
}
