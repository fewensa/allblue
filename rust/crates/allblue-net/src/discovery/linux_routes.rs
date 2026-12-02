use crate::socket_sys::invalid;
use std::{
    io,
    net::{IpAddr, Ipv4Addr},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};
/// Query the kernel's IPv4 route dump and choose the interface's lowest-metric default.
pub(crate) fn gateway(index: u32) -> io::Result<Option<IpAddr>> {
    // SAFETY: socket returns a new owned descriptor on success.
    let raw = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_ROUTE,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: raw is a new, valid fd with no other owner.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut req = [0u8; 28];
    req[..4].copy_from_slice(&28u32.to_ne_bytes());
    req[4..6].copy_from_slice(&libc::RTM_GETROUTE.to_ne_bytes());
    req[6..8].copy_from_slice(&((libc::NLM_F_REQUEST | libc::NLM_F_DUMP) as u16).to_ne_bytes());
    req[8..12].copy_from_slice(&1u32.to_ne_bytes());
    req[16] = libc::AF_INET as u8;
    // SAFETY: zero is valid for the kernel destination's pid, groups and padding.
    let mut peer: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    peer.nl_family = libc::AF_NETLINK as u16;
    // SAFETY: req and peer are live and their exact lengths are passed.
    if unsafe {
        libc::sendto(
            fd.as_raw_fd(),
            req.as_ptr().cast(),
            req.len(),
            0,
            (&raw const peer).cast(),
            size_of_val(&peer) as _,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut best = None;
    let mut buf = vec![0u8; 65536];
    loop {
        // SAFETY: buf is writable up to its length.
        let n = unsafe {
            libc::recv(
                fd.as_raw_fd(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                libc::MSG_TRUNC,
            )
        };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if n == 0 || n as usize > buf.len() {
            return Err(invalid("Incomplete route dump"));
        }
        let mut data = &buf[..n as usize];
        while data.len() >= 16 {
            let len = word(data) as usize;
            if len < 16 || len > data.len() {
                return Err(invalid("Invalid route message"));
            }
            let kind = u16::from_ne_bytes([data[4], data[5]]);
            if kind == libc::NLMSG_DONE as u16 {
                return Ok(best.map(|(_, ip)| ip));
            }
            if kind == libc::NLMSG_ERROR as u16 {
                return Err(io::Error::other("Kernel rejected route query"));
            }
            if kind == libc::RTM_NEWROUTE
                && len >= 28
                && data[17] == 0
                && data[23] == libc::RTN_UNICAST
            {
                let mut attrs = &data[28..len];
                let (mut iface, mut gw, mut metric) = (0, None, 0);
                while attrs.len() >= 4 {
                    let alen = u16::from_ne_bytes([attrs[0], attrs[1]]) as usize;
                    if alen < 4 || alen > attrs.len() {
                        break;
                    }
                    if alen == 8 {
                        match u16::from_ne_bytes([attrs[2], attrs[3]]) {
                            libc::RTA_OIF => iface = word(&attrs[4..]),
                            libc::RTA_PRIORITY => metric = word(&attrs[4..]),
                            libc::RTA_GATEWAY => {
                                gw = Some(IpAddr::V4(Ipv4Addr::new(
                                    attrs[4], attrs[5], attrs[6], attrs[7],
                                )))
                            }
                            _ => {}
                        }
                    }
                    attrs = attrs.get(alen.next_multiple_of(4)..).unwrap_or_default();
                }
                if let Some(ip) =
                    gw.filter(|_| iface == index && best.is_none_or(|(m, _)| metric < m))
                {
                    best = Some((metric, ip))
                }
            }
            data = data.get(len.next_multiple_of(4)..).unwrap_or_default();
        }
    }
}
fn word(b: &[u8]) -> u32 {
    u32::from_ne_bytes([b[0], b[1], b[2], b[3]])
}
