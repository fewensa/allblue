use super::{
    SsidMatch, WifiAccessPoint, WifiHotspotConfig, WifiHotspotInfo, WifiHotspotSession,
    WifiJoinCancellation, WifiRadioInfo,
};
use crate::NetworkBinding;
use allblue_core::ohos::{self, Op, Request, COMMAND_TIMEOUT};
use allblue_core::{Error, ErrorCode, Result};
use std::time::Duration;

pub(super) fn scan(_: Duration) -> Result<Vec<WifiAccessPoint>> {
    Err(restricted())
}

pub(super) fn connect(_: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    Err(restricted())
}

fn restricted() -> Error {
    Error::new(
        ErrorCode::Unsupported,
        "OHOS Wi-Fi scan and association controls require system access",
    )
}

pub(super) fn current() -> Result<Option<WifiHotspotInfo>> {
    let v = match ohos::host()?.call(
        Op::NetWifiInfo,
        Request {
            timeout: COMMAND_TIMEOUT,
            ..Request::default()
        },
    ) {
        Ok(reply) => reply.json()?,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if v.is_null() {
        return Ok(None);
    }
    let ssid =
        ohos::device_text(&v["ssid"]).ok_or_else(|| ohos::invalid_reply("missing Wi-Fi SSID"))?;
    let request = NetworkBinding {
        interface_name: ohos::device_text(&v["interface_name"]),
        interface_index: ohos::number(&v["interface_index"]),
        local_ip: v["local_ip"].as_str().and_then(|ip| ip.parse().ok()),
        android_network_handle: None,
    };
    let links = crate::discovery::interfaces::active().map_err(crate::socket_sys::error)?;
    let link = links
        .into_iter()
        .find(|i| {
            i.matches(&request)
                && if request == NetworkBinding::default() {
                    i.kind == crate::discovery::interfaces::InterfaceKind::Wifi
                } else {
                    true
                }
        })
        .ok_or_else(|| {
            Error::new(
                ErrorCode::NotFound,
                "No address on the OHOS Wi-Fi interface",
            )
        })?;
    let mut binding = link.binding;
    binding.android_network_handle = ohos::number(&v["network_handle"]);
    let local_ip = binding
        .local_ip
        .ok_or_else(|| ohos::invalid_reply("missing Wi-Fi address"))?;
    let gateway_ip = binding.interface_index.and_then(|index| {
        crate::discovery::interfaces::routes::gateway(index)
            .ok()
            .flatten()
    });
    Ok(Some(WifiHotspotInfo {
        ssid,
        binding,
        local_ip,
        prefix_len: link.prefix_len,
        gateway_ip,
        radio: WifiRadioInfo {
            bssid: ohos::device_text(&v["bssid"]),
            frequency_mhz: ohos::number(&v["frequency_mhz"]),
            ..WifiRadioInfo::default()
        },
    }))
}

pub(super) fn matching(ssid: &SsidMatch) -> Result<Option<WifiHotspotInfo>> {
    Ok(current()?.filter(|info| ssid.matches(&info.ssid)))
}

pub(super) fn selected(
    link: &WifiHotspotInfo,
    cancel: &WifiJoinCancellation,
) -> Result<Option<WifiHotspotInfo>> {
    cancel.check()?;
    Ok(current()?.filter(|info| {
        info.ssid == link.ssid
            && info.binding.android_network_handle == link.binding.android_network_handle
    }))
}

#[cfg(target_env = "ohos")]
pub(crate) fn bind_socket(handle: u64, fd: std::os::fd::RawFd) -> std::io::Result<()> {
    use std::{io, sync::OnceLock};
    #[repr(C)]
    struct NetHandle {
        net_id: i32,
    }
    type Bind = unsafe extern "C" fn(i32, *mut NetHandle) -> i32;
    static BIND: OnceLock<Option<Bind>> = OnceLock::new();

    let net_id = i32::try_from(handle)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid OHOS network ID"))?;
    let bind = BIND
        .get_or_init(|| {
            // SAFETY: library and symbol are constant C strings. A successful lookup
            // retains the module for the lifetime of the cached function pointer.
            unsafe {
                let library = libc::dlopen(
                    c"libnet_connection.so".as_ptr(),
                    libc::RTLD_NOW | libc::RTLD_LOCAL,
                );
                if library.is_null() {
                    return None;
                }
                let address = libc::dlsym(library, c"OH_NetConn_BindSocket".as_ptr());
                if address.is_null() {
                    libc::dlclose(library);
                    return None;
                }
                // NetConn_NetHandle in net_connection_type.h contains one int32_t.
                Some(std::mem::transmute::<*mut libc::c_void, Bind>(address))
            }
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "OH_NetConn_BindSocket is unavailable",
            )
        })?;
    // SAFETY: fd is borrowed from a live socket, and the handle is valid for this call.
    let status = unsafe { bind(fd, &mut NetHandle { net_id }) };
    if status == 0 {
        return Ok(());
    }
    let kind = match status {
        201 => io::ErrorKind::PermissionDenied,
        401 => io::ErrorKind::InvalidInput,
        801 => io::ErrorKind::Unsupported,
        _ => io::ErrorKind::Other,
    };
    Err(io::Error::new(
        kind,
        format!("OH_NetConn_BindSocket failed ({status})"),
    ))
}

pub(crate) fn process_binding(selected: &NetworkBinding) -> Result<ohos::Handle> {
    let net_id = selected
        .android_network_handle
        .filter(|&n| n > 0 && n <= i32::MAX as u64)
        .ok_or_else(|| {
            Error::new(
                ErrorCode::InvalidArg,
                "A selected OHOS network ID is required",
            )
        })?;
    ohos::host()?
        .open_with_close(
            Op::NetBindProcess,
            Request {
                timeout: COMMAND_TIMEOUT,
                arg3: net_id,
                ..Request::default()
            },
            Op::NetUnbindProcess,
        )
        .map_err(Into::into)
}

#[cfg(test)]
#[path = "../../tests/unit/ohos.rs"]
mod tests;
