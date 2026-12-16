use crate::{abi::allblue_status_t, boundary::*, net_abi::*};
use std::{ffi::c_void, ptr};
#[cfg(feature = "net")]
use {
    allblue_core::Result,
    allblue_net::*,
    std::{ffi::CString, time::Duration},
};

#[derive(Clone)]
pub struct WifiCancellation {
    #[cfg(feature = "net")]
    token: WifiJoinCancellation,
}
#[no_mangle]
pub extern "C" fn allblue_wifi_cancellation_new() -> *mut WifiCancellation {
    Box::into_raw(Box::new(WifiCancellation {
        #[cfg(feature = "net")]
        token: WifiJoinCancellation::default(),
    }))
}
/// Signal all joins using this token. Keep the token live through connect and cancel.
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_cancel(token: *const WifiCancellation) {
    #[cfg(feature = "net")]
    // SAFETY: caller keeps its token live for the duration of this call.
    if let Some(handle) = unsafe { token.as_ref() } {
        handle.token.cancel();
    }
    #[cfg(not(feature = "net"))]
    let _ = token;
}
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_cancellation_free(token: *mut WifiCancellation) {
    if !token.is_null() {
        // SAFETY: the caller releases the owned token once, after all borrowers finish.
        drop(unsafe { Box::from_raw(token) });
    }
}
/// Opaque owned radio association.
pub struct WifiSession {
    #[cfg(feature = "net")]
    session: WifiHotspotSession,
}
#[repr(C)]
struct WithRadio<T> {
    base: T,
    radio: allblue_wifi_radio_t,
}
#[cfg(feature = "net")]
fn radio(info: &WifiRadioInfo, bssid: Option<&CString>) -> allblue_wifi_radio_t {
    allblue_wifi_radio_t {
        bssid: bssid.map_or(ptr::null(), |s| s.as_ptr()),
        band: info.band() as u8,
        has_rssi: info.rssi_dbm.is_some().into(),
        rssi_dbm: info.rssi_dbm.unwrap_or_default(),
        frequency_mhz: info.frequency_mhz.unwrap_or_default(),
        has_timestamp: info.seen_timestamp_ms.is_some().into(),
        seen_timestamp_ms: info.seen_timestamp_ms.unwrap_or_default(),
    }
}
/// Borrow radio measurements from the original scan callback pointer until return.
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_access_point_radio(
    ap: *const allblue_wifi_access_point_t,
) -> *const allblue_wifi_radio_t {
    // SAFETY: the callback pointer identifies the first field of a live WithRadio.
    unsafe { ap.cast::<WithRadio<allblue_wifi_access_point_t>>().as_ref() }
        .map_or(ptr::null(), |p| &p.radio)
}
/// Borrow radio measurements from the original link callback pointer until return.
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_info_radio(
    info: *const allblue_wifi_info_t,
) -> *const allblue_wifi_radio_t {
    // SAFETY: the callback pointer identifies the first field of a live WithRadio.
    unsafe { info.cast::<WithRadio<allblue_wifi_info_t>>().as_ref() }
        .map_or(ptr::null(), |p| &p.radio)
}
#[cfg(feature = "net")]
fn notify(info: &WifiHotspotInfo, callback: allblue_wifi_info_fn, ctx: *mut c_void) -> Result<()> {
    let Some(cb) = callback else { return Ok(()) };
    let cstr = |s: String| CString::new(s).map_err(|_| invalid("Invalid Wi-Fi information string"));
    let ssid = cstr(info.ssid.clone())?;
    let local = cstr(info.local_ip.to_string())?;
    let name = info.binding.interface_name.clone().map(cstr).transpose()?;
    let gateway = info.gateway_ip.map(|ip| cstr(ip.to_string())).transpose()?;
    let bssid = info.bssid.clone().map(cstr).transpose()?;
    let full = WithRadio {
        radio: radio(&info.radio, bssid.as_ref()),
        base: allblue_wifi_info_t {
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
    };
    cb(std::ptr::from_ref(&full).cast(), ctx);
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
        if cfg!(target_os = "ios") {
            return Err(allblue_core::Error::new(
                allblue_core::ErrorCode::Unsupported,
                "Wi-Fi access-point scans are not supported on iOS.",
            ));
        }
        #[cfg(feature = "net")]
        {
            let cb = callback.ok_or_else(|| invalid("Missing access point callback"))?;
            for ap in WifiHotspot::scan_access_points(Duration::from_millis(timeout_ms.into()))? {
                let ssid = CString::new(ap.ssid).map_err(|_| invalid("Invalid SSID"))?;
                let bssid = ap.radio.bssid.as_deref().and_then(|s| CString::new(s).ok());
                let full = WithRadio {
                    radio: radio(&ap.radio, bssid.as_ref()),
                    base: allblue_wifi_access_point_t {
                        ssid: ssid.as_ptr(),
                        security: ap.security as i32,
                    },
                };
                cb(std::ptr::from_ref(&full).cast(), ctx);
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
#[cfg(feature = "net")]
pub(crate) unsafe fn config(o: allblue_wifi_config_t) -> Result<WifiHotspotConfig> {
    // SAFETY: the caller keeps the nested strings and cancellation token live while parsing.
    unsafe {
        let ssid = crate::net::required(o.ssid)?;
        let mut cfg = WifiHotspotConfig::new(if o.match_prefix == 0 {
            SsidMatch::Exact(ssid)
        } else {
            SsidMatch::Prefix(ssid)
        });
        cfg.cancellation = o.cancellation.as_ref().map(|handle| handle.token.clone());
        cfg.passphrase = crate::net::text(o.passphrase)?;
        cfg.security = match o.security {
            0 => WifiSecurity::Open,
            1 => WifiSecurity::Wpa2Personal,
            2 => WifiSecurity::Wpa3Personal,
            3 => WifiSecurity::Unsupported,
            _ => return Err(invalid("Invalid Wi-Fi security")),
        };
        cfg.join_once = o.persistent == 0;
        if o.timeout_ms > 0 {
            cfg.timeout = Duration::from_millis(o.timeout_ms.into())
        }
        Ok(cfg)
    }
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
                let cfg = config(o)?;
                let cancel = cfg.cancellation.clone();
                let session = WifiHotspot::connect(cfg)?;
                notify(session.info(), callback, ctx)?;
                // A caller can cancel while processing the information callback.
                if cancel.is_some_and(|token| token.is_cancelled()) {
                    return Err(allblue_core::Error::cancelled("Wi-Fi join cancelled"));
                }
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

/// Opaque subscription independent of the session handle's lifetime.
pub struct WifiStateWatch {
    #[cfg(feature = "net")]
    watch: WifiHotspotStateWatch,
}

/// Subscribe to new observations of this session. Keep the session live through this call.
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_session_watch_state(
    session: *const WifiSession,
    out: *mut *mut WifiStateWatch,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller keeps the session live and supplies writable handle storage.
        unsafe {
            output(out, ptr::null_mut())?;
            #[cfg(feature = "net")]
            {
                let watch = handle(session)?.session.watch_state()?;
                output(out, Box::into_raw(Box::new(WifiStateWatch { watch })))
            }
            #[cfg(not(feature = "net"))]
            {
                let _ = session;
                Err(crate::net::unavailable())
            }
        }
    })
}

/// Read a state, or -1 on completion. Zero milliseconds polls; no value yet returns TIMEOUT.
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_state_next(
    watch: *const WifiStateWatch,
    timeout_ms: u32,
    out_state: *mut i32,
) -> allblue_status_t {
    status(|| {
        // SAFETY: the caller keeps the watch live and supplies writable state storage.
        unsafe {
            output(out_state, -1)?;
            #[cfg(feature = "net")]
            {
                let state = handle(watch)?
                    .watch
                    .next(Duration::from_millis(timeout_ms.into()))?;
                output(out_state, state.map_or(-1, |s| s as i32))
            }
            #[cfg(not(feature = "net"))]
            {
                let _ = (watch, timeout_ms);
                Err(crate::net::unavailable())
            }
        }
    })
}

/// End this watch and wake readers. The handle remains live through concurrent reads.
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_state_cancel(watch: *const WifiStateWatch) {
    #[cfg(feature = "net")]
    guard((), || {
        // SAFETY: the caller keeps the watch allocated throughout this call.
        if let Some(watch) = unsafe { watch.as_ref() } {
            watch.watch.cancel();
        }
        Ok(())
    });
    #[cfg(not(feature = "net"))]
    let _ = watch;
}

/// Free an owned watch once all its reads and cancel calls have returned.
#[no_mangle]
pub unsafe extern "C" fn allblue_wifi_state_free(watch: *mut WifiStateWatch) {
    if !watch.is_null() {
        // SAFETY: ownership of the original allocation is returned exactly once.
        drop(unsafe { Box::from_raw(watch) });
    }
}
