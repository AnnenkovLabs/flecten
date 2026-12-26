//! The addresses of the network cards that leave this computer.

use std::net::Ipv4Addr;

#[derive(Default)]
pub(super) struct Interface {
    pub(super) mac: Option<String>,
    pub(super) v4: Option<(Ipv4Addr, Ipv4Addr)>,
}

#[cfg(unix)]
fn mac_text(bytes: &[u8]) -> String {
    let parts: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    parts.join(":")
}

/// One entry for each address of each interface that is in use and not a loopback: a bridge
/// without anything on it keeps its address, but nobody can be reached there.
#[cfg(unix)]
pub(super) fn interfaces() -> Vec<Interface> {
    use std::collections::HashMap;
    use std::ffi::{CStr, CString};

    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills `list`, which freeifaddrs releases below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return Vec::new();
    }
    let mut macs: HashMap<CString, String> = HashMap::new();
    let mut addresses = Vec::new();
    let mut at = list;
    while !at.is_null() {
        // SAFETY: a node of the list is valid until freeifaddrs.
        let entry = unsafe { &*at };
        at = entry.ifa_next;
        let flags = entry.ifa_flags as i32;
        let in_use = flags & (libc::IFF_UP | libc::IFF_RUNNING | libc::IFF_LOOPBACK)
            == libc::IFF_UP | libc::IFF_RUNNING;
        if !in_use || entry.ifa_addr.is_null() {
            continue;
        }
        // SAFETY: the name is a terminated string of the node.
        let name = unsafe { CStr::from_ptr(entry.ifa_name) }.to_owned();
        // SAFETY: ifa_addr is not null and names its own family.
        match i32::from(unsafe { (*entry.ifa_addr).sa_family }) {
            libc::AF_INET => {
                // SAFETY: AF_INET addresses and their masks are sockaddr_in.
                let read = |address: *mut libc::sockaddr| unsafe {
                    let inet = &*address.cast::<libc::sockaddr_in>();
                    Ipv4Addr::from(u32::from_be(inet.sin_addr.s_addr))
                };
                if !entry.ifa_netmask.is_null() {
                    addresses.push((name, Some((read(entry.ifa_addr), read(entry.ifa_netmask)))));
                }
            }
            libc::AF_INET6 => addresses.push((name, None)),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            libc::AF_PACKET => {
                // SAFETY: AF_PACKET addresses are sockaddr_ll.
                let link = unsafe { &*entry.ifa_addr.cast::<libc::sockaddr_ll>() };
                if link.sll_halen == 6 {
                    macs.insert(name, mac_text(&link.sll_addr[..6]));
                }
            }
            #[cfg(target_os = "macos")]
            libc::AF_LINK => {
                // SAFETY: AF_LINK addresses are sockaddr_dl; the hardware address follows the name.
                let link = unsafe { &*entry.ifa_addr.cast::<libc::sockaddr_dl>() };
                if link.sdl_alen == 6 {
                    let data = link.sdl_data.as_ptr().cast::<u8>();
                    // SAFETY: nlen bytes of name and alen bytes of address are within the node.
                    let bytes = unsafe {
                        std::slice::from_raw_parts(data.add(usize::from(link.sdl_nlen)), 6)
                    };
                    macs.insert(name, mac_text(bytes));
                }
            }
            _ => {}
        }
    }
    // SAFETY: `list` came from getifaddrs and nothing borrows it any more.
    unsafe { libc::freeifaddrs(list) };
    addresses
        .into_iter()
        .map(|(name, v4)| Interface {
            mac: macs.get(&name).cloned(),
            v4,
        })
        .collect()
}

#[cfg(windows)]
pub(super) fn interfaces() -> Vec<Interface> {
    const SCRIPT: &str = "Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -ne '127.0.0.1' } | ForEach-Object { $m = (Get-NetAdapter -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue).MacAddress; \"$($_.IPAddress) $($_.PrefixLength) $m\" }";
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let address: Ipv4Addr = fields.next()?.parse().ok()?;
            let prefix: u32 = fields.next()?.parse().ok()?;
            let mask = u32::MAX.checked_shl(32 - prefix.min(32)).unwrap_or(0);
            let mac = fields
                .next()
                .map(|mac| mac.replace('-', ":").to_lowercase());
            Some(Interface {
                mac,
                v4: Some((address, Ipv4Addr::from(mask))),
            })
        })
        .collect()
}
