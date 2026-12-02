use super::*;
use crate::NetworkBinding;
#[path = "linux_command.rs"]
mod command;
use allblue_core::{Error, ErrorCode, Result};
use command::nm;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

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
fn link_info(ssid: String, name: &str) -> Result<WifiHotspotInfo> {
    let mut details = types::info(
        ssid,
        NetworkBinding {
            interface_name: Some(name.into()),
            ..Default::default()
        },
    )?;
    if details.gateway_ip.is_none() {
        // A never-default profile keeps the DHCP router outside the route table.
        let lease = nm(
            &["--get-values", "DHCP4.OPTION", "device", "show", name],
            Duration::from_secs(5),
            None,
        )?;
        details.gateway_ip = lease.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            if key.trim() != "routers" {
                return None;
            }
            value.split_ascii_whitespace().next()?.parse().ok()
        });
    }
    Ok(details)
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
            return link_info(ssid.into(), name).map(Some);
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
        "ipv4.never-default",
        "yes",
        "ipv6.never-default",
        "yes",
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
        link_info(ssid, name.trim())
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
