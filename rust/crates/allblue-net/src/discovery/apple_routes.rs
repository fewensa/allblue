use std::{
    io,
    net::{IpAddr, Ipv4Addr},
    ptr,
};
pub(crate) fn gateway(index: u32) -> io::Result<Option<IpAddr>> {
    let mut mib = [
        libc::CTL_NET,
        libc::PF_ROUTE,
        0,
        libc::AF_INET,
        libc::NET_RT_DUMP,
        0,
    ];
    let mut size = 0;
    // SAFETY: sysctl reads the six integer selectors and writes the required buffer length.
    if unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            6,
            ptr::null_mut(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut bytes = vec![0u8; size];
    // SAFETY: size matches bytes capacity and sysctl writes at most that many bytes.
    if unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            6,
            bytes.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut data = &bytes[..size];
    while data.len() >= size_of::<libc::rt_msghdr>() {
        // SAFETY: the full header fits and is read without alignment requirements.
        let h = unsafe { data.as_ptr().cast::<libc::rt_msghdr>().read_unaligned() };
        let len = h.rtm_msglen as usize;
        if len < size_of::<libc::rt_msghdr>() || len > data.len() {
            break;
        }
        if u32::from(h.rtm_index) == index && h.rtm_flags & libc::RTF_GATEWAY != 0 {
            let mut addrs = &data[size_of::<libc::rt_msghdr>()..len];
            let mut default = false;
            for bit in 0..8 {
                if h.rtm_addrs & (1 << bit) == 0 {
                    continue;
                }
                if addrs.len() < 2 {
                    break;
                }
                let alen = usize::from(addrs[0]);
                if alen > addrs.len() {
                    break;
                }
                if alen >= 8 && i32::from(addrs[1]) == libc::AF_INET {
                    let ip = Ipv4Addr::new(addrs[4], addrs[5], addrs[6], addrs[7]);
                    if bit == 0 {
                        default = ip.is_unspecified()
                    } else if bit == 1 && default {
                        return Ok(Some(ip.into()));
                    }
                }
                addrs = addrs
                    .get(alen.max(1).next_multiple_of(4)..)
                    .unwrap_or_default();
            }
        }
        data = &data[len..];
    }
    Ok(None)
}
