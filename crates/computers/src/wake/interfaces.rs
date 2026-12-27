//! The addresses of the network cards that leave this computer.

use std::net::Ipv4Addr;

#[derive(Default)]
pub(super) struct Interface {
    pub(super) mac: Option<String>,
    pub(super) v4: Option<(Ipv4Addr, Ipv4Addr)>,
}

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
    // SAFETY: a node of the list is valid until freeifaddrs, and the last one points to null.
    while let Some(entry) = unsafe { at.as_ref() } {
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
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        GetAdaptersAddresses, IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut bytes: u32 = 16 * 1024;
    let mut buffer: Vec<u64>;
    loop {
        buffer = vec![0; bytes.div_ceil(8) as usize];
        let list = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `buffer` has room for `bytes` and the alignment of the entries.
        let done = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET),
                flags,
                std::ptr::null(),
                list,
                &mut bytes,
            )
        };
        match done {
            ERROR_SUCCESS => break,
            // `bytes` is now what the list needs.
            ERROR_BUFFER_OVERFLOW => {}
            _ => return Vec::new(),
        }
    }
    let mut found = Vec::new();
    let mut at = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !at.is_null() {
        // SAFETY: an entry of the list lies in `buffer`, and so does all it points to.
        let adapter = unsafe { &*at };
        at = adapter.Next;
        if adapter.OperStatus != IfOperStatusUp || adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }
        let mac =
            (adapter.PhysicalAddressLength == 6).then(|| mac_text(&adapter.PhysicalAddress[..6]));
        let mut unicast = adapter.FirstUnicastAddress;
        while !unicast.is_null() {
            // SAFETY: as above; only IPv4 was asked for, so every address is a SOCKADDR_IN.
            let (entry, address) = unsafe {
                let entry = &*unicast;
                let inet = &*entry.Address.lpSockaddr.cast::<SOCKADDR_IN>();
                (entry, u32::from_be(inet.sin_addr.S_un.S_addr))
            };
            unicast = entry.Next;
            let host_bits = 32 - u32::from(entry.OnLinkPrefixLength).min(32);
            let mask = u32::MAX.checked_shl(host_bits).unwrap_or(0);
            found.push(Interface {
                mac: mac.clone(),
                v4: Some((Ipv4Addr::from(address), Ipv4Addr::from(mask))),
            });
        }
    }
    found
}
