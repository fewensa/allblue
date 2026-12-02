use super::{types::info, *};
use crate::{socket_sys::error, NetworkBinding};
use allblue_core::{Error, ErrorCode, Result};
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn nm(args: &[&str], timeout: Duration, secret: Option<&str>) -> Result<String> {
    let mut cmd = Command::new("nmcli");
    cmd.env("LC_ALL", "C")
        .args([
            "--wait",
            &timeout.as_secs().max(1).to_string(),
            "--terse",
            "--escape",
            "no",
        ])
        .args(args)
        .stdin(if secret.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Error::new(ErrorCode::Unsupported, "NetworkManager client unavailable")
        } else {
            error(e)
        }
    })?;
    if let Some(s) = secret {
        if let Some(mut input) = child.stdin.take() {
            if let Err(e) = writeln!(input, "802-11-wireless-security.psk:{s}") {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error(e));
            }
        }
    }
    let output = child.wait_with_output().map_err(error)?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        let code = if output.status.code() == Some(3) {
            ErrorCode::Timeout
        } else if message.contains("authorized") || message.contains("permission") {
            ErrorCode::Permission
        } else {
            ErrorCode::Io
        };
        return Err(Error::new(code, message.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
pub(super) fn scan(timeout: Duration) -> Result<Vec<WifiAccessPoint>> {
    let rows = nm(
        &[
            "--fields",
            "SECURITY,SSID",
            "device",
            "wifi",
            "list",
            "--rescan",
            "yes",
        ],
        timeout,
        None,
    )?;
    Ok(rows
        .lines()
        .filter_map(|r| {
            let (security, ssid) = r.split_once(':')?;
            if ssid.is_empty() {
                return None;
            }
            let security = if security.contains("WPA3") {
                WifiSecurity::Wpa3Personal
            } else if security.contains("WPA") {
                WifiSecurity::Wpa2Personal
            } else {
                WifiSecurity::Open
            };
            Some(WifiAccessPoint {
                ssid: ssid.into(),
                security,
            })
        })
        .collect())
}
pub(super) fn current() -> Result<Option<WifiHotspotInfo>> {
    let rows = nm(
        &[
            "--fields",
            "IN-USE,DEVICE,SSID",
            "device",
            "wifi",
            "list",
            "--rescan",
            "no",
        ],
        Duration::from_secs(5),
        None,
    )?;
    for row in rows.lines() {
        if let Some((name, ssid)) = row.strip_prefix("*:").and_then(|r| r.split_once(':')) {
            return info(
                ssid.into(),
                NetworkBinding {
                    interface_name: Some(name.into()),
                    ..Default::default()
                },
            )
            .map(Some);
        }
    }
    Ok(None)
}
pub(super) fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    let ssid = match &cfg.ssid {
        SsidMatch::Exact(s) => s.clone(),
        SsidMatch::Prefix(_) => {
            scan(cfg.timeout)?
                .into_iter()
                .find(|ap| cfg.ssid.matches(&ap.ssid) && ap.security == cfg.security)
                .ok_or_else(|| Error::new(ErrorCode::NotFound, "No matching access point"))?
                .ssid
        }
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let profile = format!(
        "allblue-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let mut args = vec![
        "connection",
        "add",
        "save",
        if cfg.join_once { "no" } else { "yes" },
        "type",
        "wifi",
        "ifname",
        "*",
        "con-name",
        &profile,
        "ssid",
        &ssid,
        "connection.autoconnect",
        "no",
    ];
    if cfg.security != WifiSecurity::Open {
        args.extend([
            "wifi-sec.key-mgmt",
            if cfg.security == WifiSecurity::Wpa3Personal {
                "sae"
            } else {
                "wpa-psk"
            },
        ])
    }
    nm(&args, cfg.timeout, None)?;
    let activate = || {
        nm(
            &[
                "connection",
                "up",
                "id",
                &profile,
                "passwd-file",
                "/dev/stdin",
            ],
            cfg.timeout,
            cfg.passphrase.as_deref(),
        )?;
        let name = nm(
            &[
                "--get-values",
                "GENERAL.DEVICES",
                "connection",
                "show",
                "id",
                &profile,
            ],
            cfg.timeout,
            None,
        )?;
        info(
            ssid,
            NetworkBinding {
                interface_name: Some(name.trim().into()),
                ..Default::default()
            },
        )
    };
    match activate() {
        Ok(details) => Ok(WifiHotspotSession::new(details, move || {
            if cfg.join_once {
                nm(&["connection", "delete", "id", &profile], cfg.timeout, None)?;
            }
            Ok(())
        })),
        Err(e) => {
            let _ = nm(&["connection", "delete", "id", &profile], cfg.timeout, None);
            Err(e)
        }
    }
}
