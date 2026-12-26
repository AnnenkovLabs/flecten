//! The ways this computer may try to reach another one.

use std::sync::Arc;
use std::time::Duration;

use fl_proto_services::computers::{ComputerRoute, ComputerRouteKind};

use crate::pairing::{is_local_name, is_loopback, is_private, peer_address};
use crate::store::{SavedComputer, SavedRoute};
use crate::wake::Sender;

/// How the network looks to the connections; tests replace parts of it.
/// Names the network of an address.
pub type Kind = Arc<dyn Fn(&str) -> ComputerRouteKind + Send + Sync>;

#[derive(Clone, Default)]
pub struct Network {
    pub kind: Option<Kind>,
    pub send: Option<Sender>,
    /// How often a better way is looked for.
    pub better: Option<Duration>,
}

impl Network {
    pub(crate) fn kind_of(&self, url: &str) -> ComputerRouteKind {
        self.kind
            .as_ref()
            .map_or_else(|| way_kind(url), |kind| kind(url))
    }
}

/// Best first.
pub(crate) fn rank(kind: ComputerRouteKind) -> u8 {
    match kind {
        ComputerRouteKind::Local => 0,
        ComputerRouteKind::Lan => 1,
        ComputerRouteKind::Tailscale => 2,
        ComputerRouteKind::Ssh => 3,
        ComputerRouteKind::Internet => 4,
    }
}

fn tailnet(address: std::net::IpAddr) -> bool {
    match address {
        std::net::IpAddr::V4(v4) => v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]),
        std::net::IpAddr::V6(v6) => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// What kind of network an address is in.
pub fn way_kind(url: &str) -> ComputerRouteKind {
    let Ok(address) = peer_address(url) else {
        return ComputerRouteKind::Internet;
    };
    let name = address.name.as_str();
    let ip = name.parse::<std::net::IpAddr>().ok();
    if name == "localhost" || ip.is_some_and(is_loopback) {
        ComputerRouteKind::Local
    } else if name.ends_with(".ts.net") || ip.is_some_and(tailnet) {
        ComputerRouteKind::Tailscale
    } else if ip.map_or_else(|| is_local_name(name), is_private) {
        ComputerRouteKind::Lan
    } else {
        ComputerRouteKind::Internet
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Way {
    pub(crate) route: SavedRoute,
    pub(crate) kind: ComputerRouteKind,
    /// The other computer told it, so it has to prove who it is before it gets the secret.
    pub(crate) learned: bool,
}

pub(crate) fn way_key(way: &Way) -> &str {
    match &way.route {
        SavedRoute::Ssh { .. } => "ssh",
        SavedRoute::Link { url } => url,
    }
}

/// The told addresses worth keeping: origins a secret may travel to.
pub(crate) fn told_addresses(addresses: &[String]) -> Vec<String> {
    addresses
        .iter()
        .filter_map(|address| Some(peer_address(address).ok()?.origin))
        .collect()
}

/// The person's route and the learned ones, best first. A secret that was paired over https or
/// SSH never travels over plain http.
pub(crate) fn ways(saved: &SavedComputer, network: &Network) -> Vec<Way> {
    let route = &saved.route;
    let (own_url, plain) = match route {
        SavedRoute::Link { url } => (Some(url.as_str()), url.starts_with("http:")),
        SavedRoute::Ssh { .. } => (None, false),
    };
    let mut all = vec![Way {
        kind: own_url.map_or(ComputerRouteKind::Ssh, |url| network.kind_of(url)),
        route: route.clone(),
        learned: false,
    }];
    let mut seen = Vec::new();
    for url in saved.addresses.iter().flatten() {
        if seen.contains(&url) || (!plain && !url.starts_with("https:")) || own_url == Some(url) {
            continue;
        }
        seen.push(url);
        all.push(Way {
            route: SavedRoute::Link { url: url.clone() },
            kind: network.kind_of(url),
            learned: true,
        });
    }
    all.sort_by_key(|way| rank(way.kind));
    all
}

pub(crate) fn describe_way(way: &Way, active: Option<&str>) -> ComputerRoute {
    let (address, secure) = match &way.route {
        SavedRoute::Ssh { host, .. } => (host.clone(), true),
        SavedRoute::Link { url } => peer_address(url)
            .map(|peer| (peer.host, peer.secure))
            .unwrap_or_else(|_| (String::new(), true)),
    };
    ComputerRoute {
        kind: way.kind,
        address,
        secure,
        active: active == Some(way_key(way)),
        learned: way.learned,
    }
}
