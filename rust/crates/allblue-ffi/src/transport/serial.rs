use super::options::{capacity, string};
use super::*;
use allblue_serial::{DataBits, Parity, SerialEndpoint, SerialFlowControl, StopBits};

#[cfg(not(target_os = "ios"))]
use allblue_serial::{SerialBackend, SerialChannelDriver};

#[cfg(not(target_os = "ios"))]
fn platform_backend() -> Result<&'static dyn SerialBackend> {
    #[cfg(windows)]
    {
        Ok(&allblue_serial::backend::WindowsComBackend)
    }
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos"
    ))]
    {
        Ok(&allblue_serial::backend::UnixTermiosBackend)
    }
    #[cfg(target_env = "ohos")]
    {
        Ok(&allblue_serial::backend::ohos::OhosSerialBackend)
    }
    #[cfg(target_os = "android")]
    {
        Ok(&allblue_serial::backend::AndroidUsbSerialBackend)
    }
    #[cfg(not(any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        target_os = "android",
        target_env = "ohos"
    )))]
    {
        Err(unavailable_transport(Transport::Serial))
    }
}

#[cfg(not(target_os = "ios"))]
pub(super) const HOOKS: Hooks = Hooks {
    snapshot: || allblue_serial::devices(None),
    start: |sink| platform_backend()?.watch_ports(sink),
};

pub(super) unsafe fn endpoint(opts: allblue_serial_open_opts_t) -> Result<SerialEndpoint> {
    // SAFETY: the caller keeps the optional path string readable through open.
    let mut ep = SerialEndpoint::new(unsafe { string(opts.path)? }.unwrap_or_default());
    if opts.baud_rate != 0 {
        ep.baud_rate = opts.baud_rate;
    }
    ep.data_bits = match opts.data_bits {
        0 | 8 => DataBits::Eight,
        5 => DataBits::Five,
        6 => DataBits::Six,
        7 => DataBits::Seven,
        _ => return Err(invalid("Invalid serial data bits")),
    };
    ep.parity = match opts.parity {
        0 => Parity::None,
        1 => Parity::Odd,
        2 => Parity::Even,
        _ => return Err(invalid("Invalid serial parity")),
    };
    ep.stop_bits = match opts.stop_bits {
        0 | 1 => StopBits::One,
        2 => StopBits::Two,
        _ => return Err(invalid("Invalid serial stop bits")),
    };
    ep.flow_control = match opts.flow_control {
        0 => SerialFlowControl::None,
        1 => SerialFlowControl::RtsCts,
        2 => SerialFlowControl::XonXoff,
        _ => return Err(invalid("Invalid serial flow control")),
    };
    ep.android_fd = (opts.android_fd >= 0).then_some(opts.android_fd);
    ep.vid = (opts.vid != 0).then_some(opts.vid);
    ep.pid = (opts.pid != 0).then_some(opts.pid);
    ep.channel.ring_capacity = capacity(opts.ring_capacity);
    Ok(ep)
}

#[cfg(not(target_os = "ios"))]
pub(super) unsafe fn open(opts: allblue_serial_open_opts_t) -> Result<ChannelHandle> {
    // SAFETY: the caller keeps option pointers live through parsing.
    let ep = unsafe { endpoint(opts)? };
    #[cfg(any(
        target_os = "android",
        all(target_os = "linux", not(target_env = "ohos"))
    ))]
    return SerialChannelDriver::open(allblue_serial::backend::serial_backend(&ep), ep)
        .map(ChannelHandle::new);
    #[cfg(not(any(
        target_os = "android",
        all(target_os = "linux", not(target_env = "ohos"))
    )))]
    {
        if ep.android_fd.is_some() {
            return Err(unavailable_transport(Transport::Serial));
        }
        SerialChannelDriver::open(platform_backend()?, ep).map(ChannelHandle::new)
    }
}
