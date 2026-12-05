//! Apple TN3179 Local Network alert attempt without sending data.
use std::collections::BTreeSet;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// Returns whether a UDP connect was attempted. The caller checks cancellation
/// or deadline before each attempt. The OS may allow or deny it independently.
pub fn probe<E>(mut check: impl FnMut() -> Result<(), E>) -> Result<bool, E> {
    let scopes = interface_scopes();
    let mut attempted = false;
    for scope in scopes {
        for _ in 0..2 {
            check()?;
            attempted |= attempt(scope, udp_socket, connect);
        }
    }
    Ok(attempted)
}

fn interface_scopes() -> BTreeSet<u32> {
    let mut first = std::ptr::null_mut();
    let mut scopes = BTreeSet::new();
    // SAFETY: all address and name pointers belong to the list until freeifaddrs.
    unsafe {
        if libc::getifaddrs(&mut first) != 0 || first.is_null() {
            return scopes;
        }
        let mut next = first;
        while let Some(interface) = next.as_ref() {
            next = interface.ifa_next;
            let required = (libc::IFF_UP | libc::IFF_RUNNING | libc::IFF_BROADCAST) as u32;
            if interface.ifa_flags & required != required || interface.ifa_name.is_null() {
                continue;
            }
            let Some(addr) = interface.ifa_addr.as_ref() else {
                continue;
            };
            if i32::from(addr.sa_family) != libc::AF_INET6
                || usize::from(addr.sa_len) < std::mem::size_of::<libc::sockaddr_in6>()
            {
                continue;
            }
            let ipv6 = &*interface.ifa_addr.cast::<libc::sockaddr_in6>();
            let bytes = ipv6.sin6_addr.s6_addr;
            if bytes[0] == 0xfe && bytes[1] & 0xc0 == 0x80 {
                let index = libc::if_nametoindex(interface.ifa_name);
                if index != 0 {
                    scopes.insert(index);
                }
            }
        }
        libc::freeifaddrs(first);
    }
    scopes
}

fn udp_socket() -> Option<OwnedFd> {
    // SAFETY: on success the new descriptor belongs exclusively to this call.
    let fd = unsafe { libc::socket(libc::AF_INET6, libc::SOCK_DGRAM, 0) };
    if fd < 0 {
        return None;
    }
    // SAFETY: socket returned a fresh, live descriptor.
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: fcntl sets close-on-exec on this live descriptor. On failure it is dropped.
    (unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } >= 0).then_some(socket)
}

fn attempt<S>(
    scope: u32,
    socket: impl FnOnce() -> Option<S>,
    connect: impl FnOnce(&S, &libc::sockaddr_in6),
) -> bool {
    let Some(socket) = socket() else {
        return false;
    };
    let mut bytes = [0; 16];
    bytes[..2].copy_from_slice(&[0xfe, 0x80]);
    // TN3179 uses random peer IDs and the discard port. UDP connect sends no payload.
    // SAFETY: the writable slice contains exactly the bytes to randomize.
    unsafe { libc::arc4random_buf(bytes[8..].as_mut_ptr().cast(), 8) };
    let address = libc::sockaddr_in6 {
        sin6_len: std::mem::size_of::<libc::sockaddr_in6>() as u8,
        sin6_family: libc::AF_INET6 as libc::sa_family_t,
        sin6_port: 9u16.to_be(),
        sin6_flowinfo: 0,
        sin6_addr: libc::in6_addr { s6_addr: bytes },
        sin6_scope_id: scope,
    };
    connect(&socket, &address);
    true
}

fn connect(socket: &OwnedFd, address: &libc::sockaddr_in6) {
    // SAFETY: address lives through this UDP connect and sin6_len describes its layout.
    unsafe {
        libc::connect(
            socket.as_raw_fd(),
            std::ptr::from_ref(address).cast(),
            address.sin6_len.into(),
        );
    }
    // Dropping the owned socket closes it regardless of the connect result.
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn scoped_connect_drops_each_socket_even_when_the_connect_fails() {
        struct Socket<'a>(&'a Cell<u32>);
        impl Drop for Socket<'_> {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let closed = Cell::new(0);
        for scope in [3, 5] {
            assert!(attempt(
                scope,
                || Some(Socket(&closed)),
                |_, address| {
                    assert_eq!(address.sin6_scope_id, scope);
                    assert_eq!(address.sin6_addr.s6_addr[..2], [0xfe, 0x80]);
                    assert_eq!(u16::from_be(address.sin6_port), 9);
                    // The caller ignores both successful and failed connect outcomes.
                }
            ));
        }
        assert_eq!(closed.get(), 2);
        assert!(!attempt::<Socket<'_>>(3, || None, |_, _| unreachable!()));
    }
}
