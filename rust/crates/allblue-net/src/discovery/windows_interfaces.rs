use super::{broadcast, Interface, InterfaceKind};
use crate::NetworkBinding;
use std::{
    ffi::CStr,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    ptr,
};
use windows_sys::Win32::{NetworkManagement::IpHelper::*, Networking::WinSock::*};
unsafe fn ip(addr: SOCKET_ADDRESS) -> Option<IpAddr> {
    // SAFETY: GetAdaptersAddresses supplies a sockaddr of the given family and length.
    unsafe {
        match addr.lpSockaddr.as_ref()?.sa_family {
            AF_INET => Some(
                Ipv4Addr::from(
                    (*addr.lpSockaddr.cast::<SOCKADDR_IN>())
                        .sin_addr
                        .S_un
                        .S_addr
                        .to_ne_bytes(),
                )
                .into(),
            ),
            AF_INET6 => Some(
                Ipv6Addr::from((*addr.lpSockaddr.cast::<SOCKADDR_IN6>()).sin6_addr.u.Byte).into(),
            ),
            _ => None,
        }
    }
}
pub fn active() -> io::Result<Vec<Interface>> {
    let mut len = 15000;
    loop {
        let mut storage = vec![0u64; (len as usize).div_ceil(8)];
        let head = storage.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: storage is aligned and has at least len writable bytes.
        let rc = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.into(),
                GAA_FLAG_INCLUDE_GATEWAYS,
                ptr::null(),
                head,
                &mut len,
            )
        };
        if rc == 111 {
            continue;
        }
        if rc == 232 {
            return Ok(Vec::new());
        }
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        let mut out = Vec::new();
        let mut next = head;
        // SAFETY: the linked addresses and strings are valid inside the live OS-filled buffer.
        unsafe {
            while let Some(adapter) = next.as_ref() {
                next = adapter.Next;
                if adapter.OperStatus != 1 {
                    continue;
                }
                let name = CStr::from_ptr(adapter.AdapterName.cast())
                    .to_string_lossy()
                    .into_owned();
                let mut u = adapter.FirstUnicastAddress;
                while let Some(a) = u.as_ref() {
                    u = a.Next;
                    let Some(addr) = ip(a.Address) else { continue };
                    let idx = if addr.is_ipv4() {
                        adapter.Anonymous1.Anonymous.IfIndex
                    } else {
                        adapter.Ipv6IfIndex
                    };
                    let mut g = adapter.FirstGatewayAddress;
                    let mut gateway = None;
                    while let Some(entry) = g.as_ref() {
                        gateway = ip(entry.Address).filter(|v| v.is_ipv4() == addr.is_ipv4());
                        if gateway.is_some() {
                            break;
                        }
                        g = entry.Next;
                    }
                    out.push(Interface {
                        kind: match adapter.IfType {
                            IF_TYPE_IEEE80211 => InterfaceKind::Wifi,
                            IF_TYPE_ETHERNET_CSMACD => InterfaceKind::Ethernet,
                            IF_TYPE_SOFTWARE_LOOPBACK => InterfaceKind::Loopback,
                            IF_TYPE_TUNNEL => InterfaceKind::Tunnel,
                            IF_TYPE_WWANPP | IF_TYPE_WWANPP2 => InterfaceKind::Cellular,
                            _ => InterfaceKind::Unknown,
                        },
                        binding: NetworkBinding {
                            interface_index: Some(idx),
                            interface_name: Some(name.clone()),
                            local_ip: Some(addr),
                            android_network_handle: None,
                        },
                        broadcast: broadcast(addr, a.OnLinkPrefixLength),
                        prefix_len: a.OnLinkPrefixLength,
                        gateway,
                    });
                }
            }
        }
        return Ok(out);
    }
}
