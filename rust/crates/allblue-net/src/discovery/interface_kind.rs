use super::interfaces::InterfaceKind;
use std::ffi::CStr;

#[cfg(target_os = "linux")]
pub(super) fn observe(name: &CStr) -> InterfaceKind {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};
    let path = Path::new("/sys/class/net").join(OsStr::from_bytes(name.to_bytes()));
    if path.join("wireless").is_dir() || path.join("phy80211").exists() {
        return InterfaceKind::Wifi;
    }
    match std::fs::read_to_string(path.join("type"))
        .ok()
        .as_deref()
        .map(str::trim)
    {
        Some("1") => InterfaceKind::Ethernet,
        Some("772") => InterfaceKind::Loopback,
        Some("768" | "769" | "776" | "778" | "823") => InterfaceKind::Tunnel,
        _ => InterfaceKind::Unknown,
    }
}

#[cfg(target_vendor = "apple")]
pub(super) fn observe(name: &CStr) -> InterfaceKind {
    use std::os::fd::AsRawFd;
    // Darwin net/if.h declares ifmediareq with four-byte packing, including on arm64.
    #[repr(C, packed(4))]
    struct MediaRequest {
        name: [u8; libc::IFNAMSIZ],
        current: i32,
        mask: i32,
        status: i32,
        active: i32,
        count: i32,
        list: *mut i32,
    }
    let Ok(s) = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None) else {
        return InterfaceKind::Unknown;
    };
    let mut req = MediaRequest {
        name: [0; libc::IFNAMSIZ],
        current: 0,
        mask: 0,
        status: 0,
        active: 0,
        count: 0,
        list: std::ptr::null_mut(),
    };
    let bytes = name.to_bytes_with_nul();
    let Some(slot) = req.name.get_mut(..bytes.len()) else {
        return InterfaceKind::Unknown;
    };
    slot.copy_from_slice(bytes);
    // SIOCGIFMEDIA = _IOWR('i', 56, struct ifmediareq), from Darwin sys/sockio.h.
    let cmd = 0xc0006938 | ((size_of::<MediaRequest>() as libc::c_ulong) << 16);
    // SAFETY: name is terminated, the request has the ioctl layout and a zero-length media list.
    if unsafe { libc::ioctl(s.as_raw_fd(), cmd, &mut req) } != 0 {
        return InterfaceKind::Unknown;
    }
    match req.current & 0xe0 {
        0x20 => InterfaceKind::Ethernet,
        0x80 => InterfaceKind::Wifi,
        _ => InterfaceKind::Unknown,
    }
}
