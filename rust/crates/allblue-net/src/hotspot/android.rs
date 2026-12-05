use super::*;
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::jni_ext::{sys::jvalue, Env, JavaVmSlot, Reply, Return};
use std::{net::IpAddr, time::Duration};
static RADIO: JavaVmSlot = JavaVmSlot::new();
static JOINS: std::sync::Mutex<Vec<(i64, WifiJoinCancellation)>> =
    std::sync::Mutex::new(Vec::new());
struct Pending(i64);
impl Pending {
    fn new(token: Option<WifiJoinCancellation>) -> Self {
        static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
        let Some(token) = token else { return Self(0) };
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        JOINS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((id, token));
        Self(id)
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if self.0 != 0 {
            JOINS
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .retain(|(id, _)| *id != self.0);
        }
    }
}
extern "system" fn cancelled(
    _: *mut allblue_pal::jni_ext::sys::JNIEnv,
    _: allblue_pal::jni_ext::sys::jclass,
    id: i64,
) -> bool {
    JOINS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|(key, _)| *key == id)
        .is_none_or(|(_, token)| token.is_cancelled())
}
static NET: JavaVmSlot = JavaVmSlot::new();
fn err(e: impl ToString) -> Error {
    Error::new(ErrorCode::Io, e.to_string())
}
pub fn register(env: &Env) -> Result<()> {
    // SAFETY: the Java static native method accepts one long and returns a JNI boolean.
    unsafe {
        env.register(
            c"io/allblue/android/ALLBlueWifiHotspotBridge",
            &[allblue_pal::jni_ext::sys::JNINativeMethod {
                name: c"joinCancelled".as_ptr().cast_mut(),
                signature: c"(J)Z".as_ptr().cast_mut(),
                fnPtr: cancelled as *mut std::ffi::c_void,
            }],
        )
    }
    .map_err(err)?;
    RADIO
        .install(
            env,
            c"io/allblue/android/ALLBlueWifiHotspotBridge",
            &[
                (c"scanDetailed", c"(J)[Ljava/lang/String;"),
                (c"currentDetailed", c"()[Ljava/lang/String;"),
                (
                    c"connectDetailed",
                    c"(Ljava/lang/String;ZLjava/lang/String;IJJ)[Ljava/lang/String;",
                ),
                (c"close", c"(I)I"),
                (
                    c"matchingDetailed",
                    c"(Ljava/lang/String;Z)[Ljava/lang/String;",
                ),
                (c"selectedDetailed", c"(J)[Ljava/lang/String;"),
                (c"sessionDetailed", c"(I)[Ljava/lang/String;"),
                (
                    c"borrowDetailed",
                    c"(Ljava/lang/String;Z)[Ljava/lang/String;",
                ),
            ],
        )
        .map_err(err)?;
    crate::process_binding::android::register(env)?;
    NET.install(
        env,
        c"io/allblue/android/ALLBlueNetBridge",
        &[
            (c"acquireLocks", c"()I"),
            (c"releaseLocks", c"()V"),
            (c"interfacesDetailed", c"()[Ljava/lang/String;"),
            (c"bindSocket", c"(JI)I"),
        ],
    )
    .map_err(err)
}
fn status(n: i32) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let code = match n {
        -2 => ErrorCode::NotFound,
        -3 => ErrorCode::Permission,
        -4 => ErrorCode::Timeout,
        -5 => ErrorCode::Disconnected,
        -11 => ErrorCode::Cancelled,
        -7 => ErrorCode::Unsupported,
        _ => ErrorCode::Io,
    };
    Err(Error::new(code, "Android network operation failed"))
}
fn rows(reply: Reply) -> Result<Vec<String>> {
    if let Reply::Strings(v) = reply {
        status(v.first().and_then(|s| s.parse().ok()).unwrap_or(-9))?;
        Ok(v)
    } else {
        Err(err("Invalid network bridge reply"))
    }
}
pub(crate) fn interfaces() -> Result<Vec<String>> {
    let env = NET.attach().map_err(err)?;
    // SAFETY: method 2 has no arguments and returns a string array.
    rows(unsafe { env.invoke(2, &[], Return::Strings) }.map_err(err)?)
}
pub(crate) fn bind_socket(handle: u64, fd: i32) -> std::io::Result<()> {
    let bind = || -> Result<()> {
        let env = NET.attach().map_err(err)?;
        // SAFETY: method 3 takes a network handle and a live borrowed socket fd.
        match unsafe {
            env.invoke(
                3,
                &[jvalue { j: handle as i64 }, jvalue { i: fd }],
                Return::Int,
            )
        }
        .map_err(err)?
        {
            Reply::Int(n) => status(n),
            _ => Err(err("Invalid network bind reply")),
        }
    };
    bind().map_err(|e| {
        std::io::Error::new(
            match e.code() {
                ErrorCode::Permission => std::io::ErrorKind::PermissionDenied,
                ErrorCode::Unsupported => std::io::ErrorKind::Unsupported,
                _ => std::io::ErrorKind::Other,
            },
            e,
        )
    })
}
pub(crate) struct Locks(bool);
pub(crate) fn locks(needed: bool) -> Result<Locks> {
    if needed {
        let env = NET.attach().map_err(err)?;
        // SAFETY: method 0 is the registered zero-argument integer acquireLocks.
        match unsafe { env.invoke(0, &[], Return::Int) }.map_err(err)? {
            Reply::Int(-3) => {
                return Err(Error::new(
                    ErrorCode::Permission,
                    "Android multicast requires android.permission.CHANGE_WIFI_MULTICAST_STATE",
                ))
            }
            Reply::Int(n) => status(n)?,
            _ => return Err(err("Invalid multicast lock reply")),
        }
    }
    Ok(Locks(needed))
}
impl Drop for Locks {
    fn drop(&mut self) {
        if self.0 {
            if let Ok(env) = NET.attach() {
                // SAFETY: method 1 is the registered zero-argument void releaseLocks.
                let _ = unsafe { env.invoke(1, &[], Return::Void) };
            }
        }
    }
}
pub(super) fn scan(timeout: Duration) -> Result<Vec<WifiAccessPoint>> {
    let env = RADIO.attach().map_err(err)?;
    // SAFETY: method 0 accepts one long and returns a string array.
    let v = rows(
        unsafe { env.invoke(0, &[jvalue { j: millis(timeout) }], Return::Strings) }.map_err(err)?,
    )?;
    Ok(v[1..]
        .chunks_exact(6)
        .map(|p| WifiAccessPoint {
            ssid: p[0].clone(),
            radio: WifiRadioInfo {
                bssid: (!p[2].is_empty()).then(|| p[2].clone()),
                rssi_dbm: p[3].parse().ok(),
                frequency_mhz: p[4].parse().ok(),
                seen_timestamp_ms: p[5].parse().ok(),
            },
            security: match p[1].as_str() {
                "1" => WifiSecurity::Wpa2Personal,
                "2" => WifiSecurity::Wpa3Personal,
                "0" => WifiSecurity::Open,
                _ => WifiSecurity::Unsupported,
            },
        })
        .collect())
}
fn millis(t: Duration) -> i64 {
    t.as_millis().min(i64::MAX as u128) as i64
}
fn link(v: &[String]) -> Result<Option<WifiHotspotInfo>> {
    if v.len() == 1 {
        return Ok(None);
    }
    if v.len() < 11 {
        return Err(err("Incomplete Android link"));
    }
    let local_ip: IpAddr = v[4].parse().map_err(err)?;
    Ok(Some(WifiHotspotInfo {
        ssid: v[1].clone(),
        radio: WifiRadioInfo {
            bssid: (!v[8].is_empty()).then(|| v[8].clone()),
            rssi_dbm: v[9].parse().ok(),
            frequency_mhz: v[10].parse().ok(),
            seen_timestamp_ms: None,
        },
        local_ip,
        prefix_len: v[5].parse().map_err(err)?,
        gateway_ip: if v[6].is_empty() {
            None
        } else {
            Some(v[6].parse().map_err(err)?)
        },
        binding: crate::NetworkBinding {
            interface_name: Some(v[2].clone()),
            interface_index: Some(v[3].parse().map_err(err)?),
            local_ip: Some(local_ip),
            android_network_handle: v[7].parse().ok(),
        },
    }))
}
pub(super) fn current() -> Result<Option<WifiHotspotInfo>> {
    let env = RADIO.attach().map_err(err)?;
    // SAFETY: current is registered without arguments and returns a string array.
    link(&rows(
        unsafe { env.invoke(1, &[], Return::Strings) }.map_err(err)?,
    )?)
}
pub(super) fn matching(pattern: &SsidMatch) -> Result<Option<WifiHotspotInfo>> {
    let env = RADIO.attach().map_err(err)?;
    let args = [
        env.string_arg(pattern.text()).map_err(err)?,
        jvalue {
            z: matches!(pattern, SsidMatch::Prefix(_)),
        },
    ];
    // SAFETY: matchingDetailed takes a live string reference and a boolean.
    link(&rows(
        unsafe { env.invoke(4, &args, Return::Strings) }.map_err(err)?,
    )?)
}
pub(super) fn borrow(pattern: &SsidMatch) -> Result<Option<WifiHotspotSession>> {
    let env = RADIO.attach().map_err(err)?;
    let args = [
        env.string_arg(pattern.text()).map_err(err)?,
        jvalue {
            z: matches!(pattern, SsidMatch::Prefix(_)),
        },
    ];
    // SAFETY: borrowDetailed takes a live string reference and a boolean.
    let v = rows(unsafe { env.invoke(7, &args, Return::Strings) }.map_err(err)?)?;
    if v.len() == 1 {
        return Ok(None);
    }
    session(&v).map(Some)
}
pub(super) fn selected(
    info: &WifiHotspotInfo,
    _: &WifiJoinCancellation,
) -> Result<Option<WifiHotspotInfo>> {
    let handle = info
        .binding
        .android_network_handle
        .ok_or_else(|| err("Missing Android network handle"))?;
    let env = RADIO.attach().map_err(err)?;
    // SAFETY: selectedDetailed takes the selected network's long handle.
    observed(rows(
        unsafe { env.invoke(5, &[jvalue { j: handle as i64 }], Return::Strings) }.map_err(err)?,
    ))
}
fn observed(rows: Result<Vec<String>>) -> Result<Option<WifiHotspotInfo>> {
    match rows {
        Err(e) if e.code() == ErrorCode::Disconnected => Ok(None),
        result => link(&result?)?
            .map(Some)
            .ok_or_else(|| err("Wi-Fi link details are unavailable")),
    }
}
pub(super) fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    if !cfg.join_once {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "Android network requests are session scoped",
        ));
    }
    let env = RADIO.attach().map_err(err)?;
    let pending = Pending::new(cfg.cancellation.clone());
    let args = [
        env.string_arg(cfg.ssid.text()).map_err(err)?,
        jvalue {
            z: matches!(cfg.ssid, SsidMatch::Prefix(_)),
        },
        env.string_arg(cfg.passphrase.as_deref().unwrap_or(""))
            .map_err(err)?,
        jvalue {
            i: cfg.security as i32,
        },
        jvalue {
            j: millis(cfg.timeout),
        },
        jvalue { j: pending.0 },
    ];
    // SAFETY: args follow the registered connect descriptor, with live local string references.
    let v = rows(unsafe { env.invoke(2, &args, Return::Strings) }.map_err(err)?)?;
    session(&v)
}
fn session(v: &[String]) -> Result<WifiHotspotSession> {
    let id = v
        .get(11)
        .ok_or_else(|| err("Missing network session"))?
        .parse()
        .map_err(err)?;
    let release = move || {
        let env = RADIO.attach().map_err(err)?;
        // SAFETY: close is registered as (I)I.
        if let Reply::Int(n) =
            unsafe { env.invoke(3, &[jvalue { i: id }], Return::Int) }.map_err(err)?
        {
            status(n)?
        }
        Ok(())
    };
    let info = match link(v).and_then(|i| i.ok_or_else(|| err("Missing network link"))) {
        Ok(info) => info,
        Err(e) => {
            let _ = release();
            return Err(e);
        }
    };
    let mut session = WifiHotspotSession::new(info, release);
    session.framework_session = Some(id);
    session.set_observer(Box::new(move |_| {
        let env = RADIO.attach().map_err(err)?;
        // SAFETY: sessionDetailed takes the integer request ID returned above.
        observed(rows(
            unsafe { env.invoke(6, &[jvalue { i: id }], Return::Strings) }.map_err(err)?,
        ))
    }));
    Ok(session)
}
