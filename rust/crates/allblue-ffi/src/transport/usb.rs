use super::options::{capacity, string};
use super::*;
use allblue_usb::{UsbBackend, UsbEndpoint};
use std::time::Duration;

#[cfg(target_os = "android")]
use allblue_usb::backend::android_host::AndroidUsbBackend as Native;
#[cfg(target_env = "ohos")]
use allblue_usb::backend::ohos::OhosUsbBackend as Native;
#[cfg(not(any(
    windows,
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
)))]
use allblue_usb::backend::LibusbBackend as Native;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
use allblue_usb::backend::NativeUsbBackend as Native;
#[cfg(windows)]
use allblue_usb::backend::WindowsAutoBackend as Native;

#[cfg(not(target_os = "ios"))]
pub(super) const HOOKS: Hooks = Hooks {
    snapshot: || allblue_usb::devices(&Native, None),
    start: |sink| allblue_usb::start_scan(&Native, sink, None),
};

fn optional_byte(n: i32) -> Result<Option<u8>> {
    if n < 0 {
        Ok(None)
    } else {
        u8::try_from(n)
            .map(Some)
            .map_err(|_| invalid("USB interface or endpoint out of range"))
    }
}

pub(super) unsafe fn endpoint(opts: allblue_usb_open_opts_t) -> Result<UsbEndpoint> {
    let mut ep = UsbEndpoint::default_for(opts.vid, opts.pid);
    // SAFETY: a non-null serial number is borrowed and terminated for the open call.
    ep.serial_number = unsafe { string(opts.serial_number)? };
    // SAFETY: the optional identity string is borrowed for this call.
    ep.device_id = unsafe { string(opts.device_id)? };
    ep.configuration_value =
        (opts.has_configuration_value != 0).then_some(opts.configuration_value);
    ep.alternate_setting = (opts.has_alternate_setting != 0).then_some(opts.alternate_setting);
    ep.detach_kernel_driver =
        (opts.detach_kernel_driver != 0).then_some(opts.detach_kernel_driver > 0);
    ep.interface_number = optional_byte(opts.interface_number)?;
    ep.in_endpoint = optional_byte(opts.in_endpoint)?;
    ep.out_endpoint = optional_byte(opts.out_endpoint)?;
    ep.backend = match opts.backend {
        0 => UsbBackend::Auto,
        1 => UsbBackend::UsbPrint,
        2 => UsbBackend::WinUsb,
        3 => UsbBackend::Libusb,
        _ => return Err(invalid("Unknown USB backend")),
    };
    use allblue_usb::ZeroLengthInPolicy::*;
    ep.zero_length_in_policy = match opts.zero_length_in_policy {
        0 => Ignore,
        1 => EmitEmptyPacket,
        2 => CloseStream,
        _ => return Err(invalid("Invalid ZLP policy")),
    };
    ep.android_fd = (opts.android_fd >= 0).then_some(opts.android_fd);
    if opts.open_timeout_ms != 0 {
        ep.open_timeout = Duration::from_millis(opts.open_timeout_ms.into());
    }
    ep.channel.ring_capacity = capacity(opts.ring_capacity);
    Ok(ep)
}

#[cfg(not(target_os = "ios"))]
pub(super) unsafe fn open(opts: allblue_usb_open_opts_t) -> Result<ChannelHandle> {
    // SAFETY: the caller keeps option pointers live through parsing.
    let ep = unsafe { endpoint(opts)? };
    allblue_usb::open_usb(ep).map(ChannelHandle::new)
}
