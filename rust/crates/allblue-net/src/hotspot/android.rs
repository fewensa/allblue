use super::*;
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::jni_ext::{sys::jvalue, Env, JavaVmSlot, Reply, Return};
use std::{net::IpAddr, time::Duration};
static RADIO: JavaVmSlot = JavaVmSlot::new();
static NET: JavaVmSlot = JavaVmSlot::new();
fn err(e: impl ToString) -> Error {
    Error::new(ErrorCode::Io, e.to_string())
}
pub fn register(env: &Env) -> Result<()> {
    RADIO
        .install(
            env,
            c"io/allblue/android/ALLBlueWifiHotspotBridge",
            &[
                (c"scan", c"(J)[Ljava/lang/String;"),
                (c"current", c"()[Ljava/lang/String;"),
                (
                    c"connect",
                    c"(Ljava/lang/String;ZLjava/lang/String;IJ)[Ljava/lang/String;",
                ),
                (c"close", c"(I)I"),
            ],
        )
        .map_err(err)?;
    NET.install(
        env,
        c"io/allblue/android/ALLBlueNetBridge",
        &[
            (c"acquireLocks", c"()I"),
            (c"releaseLocks", c"()V"),
            (c"interfaces", c"()[Ljava/lang/String;"),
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
        if let Reply::Int(n) = unsafe { env.invoke(0, &[], Return::Int) }.map_err(err)? {
            status(n)?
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
        .chunks_exact(2)
        .map(|p| WifiAccessPoint {
            ssid: p[0].clone(),
            security: match p[1].as_str() {
                "1" => WifiSecurity::Wpa2Personal,
                "2" => WifiSecurity::Wpa3Personal,
                _ => WifiSecurity::Open,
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
    if v.len() < 8 {
        return Err(err("Incomplete Android link"));
    }
    let local_ip: IpAddr = v[4].parse().map_err(err)?;
    Ok(Some(WifiHotspotInfo {
        ssid: v[1].clone(),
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
pub(super) fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    if !cfg.join_once {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "Android network requests are session scoped",
        ));
    }
    let env = RADIO.attach().map_err(err)?;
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
    ];
    // SAFETY: args follow the registered connect descriptor, with live local string references.
    let v = rows(unsafe { env.invoke(2, &args, Return::Strings) }.map_err(err)?)?;
    let id = v
        .get(8)
        .ok_or_else(|| err("Missing network session"))?
        .parse()
        .map_err(err)?;
    let info = link(&v)?.ok_or_else(|| err("Missing network link"))?;
    Ok(WifiHotspotSession::new(info, move || {
        let env = RADIO.attach().map_err(err)?;
        // SAFETY: close is registered as (I)I.
        if let Reply::Int(n) =
            unsafe { env.invoke(3, &[jvalue { i: id }], Return::Int) }.map_err(err)?
        {
            status(n)?
        }
        Ok(())
    }))
}
