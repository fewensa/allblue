use super::{broadcast, Interface, InterfaceKind};
use crate::NetworkBinding;
use std::{
    ffi::CStr,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    ptr,
};
unsafe fn ip(addr: *const libc::sockaddr) -> Option<IpAddr> {
    // SAFETY: getifaddrs supplies a live sockaddr of the indicated family.
    unsafe {
        match addr.as_ref()?.sa_family as i32 {
            libc::AF_INET => Some(
                Ipv4Addr::from(
                    (*addr.cast::<libc::sockaddr_in>())
                        .sin_addr
                        .s_addr
                        .to_ne_bytes(),
                )
                .into(),
            ),
            libc::AF_INET6 => {
                Some(Ipv6Addr::from((*addr.cast::<libc::sockaddr_in6>()).sin6_addr.s6_addr).into())
            }
            _ => None,
        }
    }
}
pub fn active() -> io::Result<Vec<Interface>> {
    let mut first = ptr::null_mut();
    // SAFETY: first receives one OS-owned list, freed once after traversal.
    if unsafe { libc::getifaddrs(&mut first) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut out = Vec::new();
    let mut kinds = std::collections::BTreeMap::new();
    let mut next = first;
    // SAFETY: all pointers used here belong to the list until freeifaddrs.
    unsafe {
        while let Some(i) = next.as_ref() {
            next = i.ifa_next;
            if i.ifa_flags & libc::IFF_UP as u32 == 0 {
                continue;
            }
            let Some(addr) = ip(i.ifa_addr) else { continue };
            let Some(mask) = ip(i.ifa_netmask) else {
                continue;
            };
            let prefix = match mask {
                IpAddr::V4(v) => u32::from(v).leading_ones(),
                IpAddr::V6(v) => u128::from(v).leading_ones(),
            } as u8;
            let name = CStr::from_ptr(i.ifa_name);
            out.push(Interface {
                kind: *kinds.entry(name.to_owned()).or_insert_with(|| {
                    if i.ifa_flags & libc::IFF_LOOPBACK as u32 != 0 {
                        InterfaceKind::Loopback
                    } else {
                        super::super::interface_kind::observe(name)
                    }
                }),
                binding: NetworkBinding {
                    interface_name: Some(name.to_string_lossy().into_owned()),
                    interface_index: Some(libc::if_nametoindex(i.ifa_name)),
                    local_ip: Some(addr),
                    android_network_handle: None,
                },
                prefix_len: prefix,
                broadcast: if i.ifa_flags & libc::IFF_BROADCAST as u32 != 0 {
                    broadcast(addr, prefix)
                } else {
                    None
                },
                gateway: None,
            });
        }
        libc::freeifaddrs(first);
    }
    Ok(out)
}
