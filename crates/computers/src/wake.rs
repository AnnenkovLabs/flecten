//! The network cards of this computer, and Wake-on-LAN for another one.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, abortable, codes};
use futures_util::future::join_all;
use tokio::net::UdpSocket;

mod interfaces;

use interfaces::interfaces;

const SEND_TIMEOUT: Duration = Duration::from_secs(5);
const PORTS: [u16; 2] = [9, 7];

/// Sends one packet; tests replace it.
pub type Sender =
    Arc<dyn Fn(Vec<u8>, Ipv4Addr, u16) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Six pairs of hex digits joined by colons, all of one case.
pub(crate) fn is_mac(text: &str) -> bool {
    let parts: Vec<&str> = text.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()))
        && !(text.bytes().any(|b| b.is_ascii_lowercase())
            && text.bytes().any(|b| b.is_ascii_uppercase()))
}

/// Hardware addresses of the network cards of this computer, for others to wake it.
pub fn hardware_addresses() -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for entry in interfaces() {
        if let Some(mac) = entry.mac
            && mac != "00:00:00:00:00:00"
            && !found.contains(&mac)
        {
            found.push(mac);
        }
    }
    found.truncate(8);
    found
}

/// The IPv4 addresses under which other computers of the network reach this one.
pub fn ipv4_addresses() -> Vec<Ipv4Addr> {
    interfaces()
        .into_iter()
        .filter_map(|entry| Some(entry.v4?.0))
        .collect()
}

/// The limited broadcast and the directed one of every IPv4 network this computer is in.
fn broadcasts() -> Vec<Ipv4Addr> {
    let mut found = vec![Ipv4Addr::BROADCAST];
    for (address, netmask) in interfaces().into_iter().filter_map(|entry| entry.v4) {
        let directed = Ipv4Addr::from(u32::from(address) | !u32::from(netmask));
        if !found.contains(&directed) {
            found.push(directed);
        }
    }
    found
}

fn udp() -> Sender {
    Arc::new(|packet, address, port| {
        Box::pin(async move {
            let failed =
                |error| Error::new(codes::IO, "cannot send a wake packet").with_source(error);
            let socket = UdpSocket::bind("0.0.0.0:0").await.map_err(failed)?;
            socket.set_broadcast(true).map_err(failed)?;
            socket
                .send_to(&packet, SocketAddr::from((address, port)))
                .await
                .map_err(failed)?;
            Ok(())
        })
    })
}

fn magic_packet(mac: &str) -> Vec<u8> {
    let bytes: Vec<u8> = mac
        .split(':')
        .filter_map(|part| u8::from_str_radix(part, 16).ok())
        .collect();
    let mut packet = vec![0xff; 6];
    for _ in 0..16 {
        packet.extend_from_slice(&bytes);
    }
    packet
}

/// Sends a Wake-on-LAN packet for every address; fails only when nothing could be sent.
pub(crate) async fn wake_up(macs: &[String], send: Option<&Sender>) -> Result<()> {
    let send = send.cloned().unwrap_or_else(udp);
    let targets = broadcasts();
    // Only now: Windows may need seconds to list its network cards.
    let signal = Abort::timeout(SEND_TIMEOUT);
    let mut sends = Vec::new();
    for mac in macs {
        let packet = magic_packet(mac);
        for address in &targets {
            for port in PORTS {
                sends.push(abortable(send(packet.clone(), *address, port), &signal));
            }
        }
    }
    if join_all(sends).await.iter().any(Result::is_ok) {
        Ok(())
    } else {
        Err(Error::new(codes::IO, "No wake packet could be sent."))
    }
}
