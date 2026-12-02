use crate::{abi::allblue_status_t, boundary::*, net_abi::*};
use std::{ffi::c_void, ptr};
#[cfg(feature = "net")]
use {
    allblue_core::Result,
    allblue_net::*,
    std::{ffi::CString, time::Duration},
};

/// Opaque owned radio association.
pub struct WifiSession {
    #[cfg(feature = "net")]
    session: WifiHotspotSession,
}
#[cfg(feature = "net")]
fn notify(info: &WifiHotspotInfo, callback: allblue_wifi_info_fn, ctx: *mut c_void) -> Result<()> {
    let Some(cb) = callback else { return Ok(()) };
    let cstr = |s: String| CString::new(s).map_err(|_| invalid("Invalid Wi-Fi information string"));
    let ssid = cstr(info.ssid.clone())?;
    let local = cstr(info.local_ip.to_string())?;
    let name = info.binding.interface_name.clone().map(cstr).transpose()?;
    let gateway = info.gateway_ip.map(|ip| cstr(ip.to_string())).transpose()?;
    cb(
        &allblue_wifi_info_t {
            ssid: ssid.as_ptr(),
            prefix_len: info.prefix_len,
            gateway_ip: gateway.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
            bind: allblue_network_binding_t {
                local_ip: local.as_ptr(),
                interface_index: info.binding.interface_index.unwrap_or(0),
                interface_name: name.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
                network_handle: info.binding.android_network_handle.unwrap_or(0),
            },
        },
        ctx,
    );
    Ok(())
}
/// Each access point is borrowed during its synchronous callback.
#[no_mangle]
pub extern "C" fn allblue_wifi_scan(
    timeout_ms: u32,
    callback: allblue_wifi_scan_fn,
    ctx: *mut c_void,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "net")]
        {
            let cb = callback.ok_or_else(|| invalid("Missing access point callback"))?;
            for ap in WifiHotspot::scan_access_points(Duration::from_millis(timeout_ms.into()))? {
                let ssid = CString::new(ap.ssid).map_err(|_| invalid("Invalid SSID"))?;
                cb(
                    &allblue_wifi_access_point_t {
                        ssid: ssid.as_ptr(),
                        security: ap.security as i32,
                    },
                    ctx,
                )
            }
            Ok(())
        }
        #[cfg(not(feature = "net"))]
        {
            let _ = (timeout_ms, callback, ctx);
            Err(crate::net::unavailable())
        }
    })
}
/// A successful call with no current network produces no callback.
#[no_mangle]
pub extern "C" fn allblue_wifi_current(
    callback: allblue_wifi_info_fn,
    ctx: *mut c_void,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "net")]
        {
            if callback.is_none() {
                return Err(invalid("Missing link callback"));
            }
            if let Some(info) = WifiHotspot::current_network()? {
                notify(&info, callback, ctx)?
            }
            Ok(())
        }
        #[cfg(not(feature = "net"))]
        {
            let _ = (callback, ctx);
            Err(crate::net::unavailable())
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_connect(
    opts: *const allblue_wifi_config_t,
    callback: allblue_wifi_info_fn,
    ctx: *mut c_void,
    out: *mut *mut WifiSession,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller supplies a writable handle slot and initialized option fields.
        unsafe {
            output(out, ptr::null_mut())?;
            let o = versioned(opts)?;
            #[cfg(feature = "net")]
            {
                let ssid = crate::net::required(o.ssid)?;
                let mut cfg = WifiHotspotConfig::new(if o.match_prefix == 0 {
                    SsidMatch::Exact(ssid)
                } else {
                    SsidMatch::Prefix(ssid)
                });
                cfg.passphrase = crate::net::text(o.passphrase)?;
                cfg.security = match o.security {
                    0 => WifiSecurity::Open,
                    1 => WifiSecurity::Wpa2Personal,
                    2 => WifiSecurity::Wpa3Personal,
                    _ => return Err(invalid("Invalid Wi-Fi security")),
                };
                cfg.join_once = o.persistent == 0;
                if o.timeout_ms > 0 {
                    cfg.timeout = Duration::from_millis(o.timeout_ms.into())
                }
                let session = WifiHotspot::connect(cfg)?;
                notify(session.info(), callback, ctx)?;
                output(out, Box::into_raw(Box::new(WifiSession { session })))
            }
            #[cfg(not(feature = "net"))]
            {
                let _ = (o, callback, ctx);
                Err(crate::net::unavailable())
            }
        }
    })
}
/// Consume an owned session. A null handle is accepted.
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_session_close(p: *mut WifiSession) -> allblue_status_t {
    status(|| {
        if !p.is_null() {
            // SAFETY: the caller returns this unique handle exactly once.
            let session = unsafe { Box::from_raw(p) };
            #[cfg(feature = "net")]
            {
                let mut session = session;
                session.session.close()?
            }
            #[cfg(not(feature = "net"))]
            drop(session);
        }
        Ok(())
    })
}
