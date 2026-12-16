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
    scan_join(timeout, None)
}
fn scan_join(
    timeout: Duration,
    cancel: Option<&WifiJoinCancellation>,
) -> Result<Vec<WifiAccessPoint>> {
    let rows = command::nm_join(
        &[
            "--fields",
            "BSSID,FREQ,SIGNAL,SECURITY,SSID",
            "device",
            "wifi",
            "list",
            "--rescan",
            "yes",
        ],
        timeout,
        None,
        cancel,
    )?;
    Ok(rows.lines().filter_map(access_point).collect())
}

fn security(field: &str) -> WifiSecurity {
    let field = field.trim();
    if field.is_empty() || field == "--" {
        return WifiSecurity::Open;
    }
    let mut result = WifiSecurity::Wpa2Personal;
    for token in field.split_ascii_whitespace() {
        match token {
            "WPA3" | "SAE" => result = WifiSecurity::Wpa3Personal,
            "WPA" | "WPA1" | "WPA2" | "RSN" => (),
            _ => return WifiSecurity::Unsupported,
        }
    }
    result
}

fn access_point(row: &str) -> Option<WifiAccessPoint> {
    let (radio, tail) = radio_row(row)?;
    let (flags, ssid) = tail.split_once(':')?;
    (!ssid.is_empty()).then(|| WifiAccessPoint {
        radio,
        security: security(flags),
        ssid: ssid.into(),
    })
}

// nmcli runs with --escape no. BSSID has a fixed width and SSID is always last.
fn radio_row(row: &str) -> Option<(WifiRadioInfo, &str)> {
    let (bssid, tail) = row.split_at_checked(17)?;
    let (frequency, rest) = tail.strip_prefix(':')?.split_once(':')?;
    let frequency_mhz = frequency
        .split_ascii_whitespace()
        .next()
        .and_then(|f| f.parse().ok());
    let (signal, rest) = rest.split_once(':')?;
    // NetworkManager reports signal quality in percent, not measured dBm.
    let rssi_dbm = signal
        .parse::<u8>()
        .ok()
        .filter(|v| *v <= 100)
        .map(|quality| i16::from(quality) / 2 - 100);
    Some((
        WifiRadioInfo {
            bssid: Some(bssid.into()),
            frequency_mhz,
            rssi_dbm,
            ..Default::default()
        },
        rest,
    ))
}

fn active_radio_row(row: &str) -> Option<(WifiRadioInfo, &str)> {
    // NetworkManager can redact BSSID and other radio properties on an active row.
    let (bssid, tail) = row.split_once(':')?;
    if matches!(bssid, "" | "--") {
        let (_, tail) = tail.split_once(':')?;
        let (_, rest) = tail.split_once(':')?;
        Some((WifiRadioInfo::default(), rest))
    } else {
        radio_row(row)
    }
}

fn link_info(
    ssid: String,
    name: &str,
    cancel: Option<&WifiJoinCancellation>,
) -> Result<WifiHotspotInfo> {
    let mut details = types::info(
        ssid,
        NetworkBinding {
            interface_name: Some(name.into()),
            ..Default::default()
        },
    )?;
    if details.gateway_ip.is_none() {
        // A never-default profile keeps the DHCP router outside the route table.
        let lease = command::nm_join(
            &["--get-values", "DHCP4.OPTION", "device", "show", name],
            Duration::from_secs(5),
            None,
            cancel,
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
    find_current(|_, _| true, None)
}
pub(super) fn matching(ssid: &SsidMatch) -> Result<Option<WifiHotspotInfo>> {
    find_current(|_, name| ssid.matches(name), None)
}
pub(super) fn selected(
    link: &WifiHotspotInfo,
    cancel: &WifiJoinCancellation,
) -> Result<Option<WifiHotspotInfo>> {
    find_current(
        |iface, _| link.binding.interface_name.as_deref() == Some(iface),
        Some(cancel),
    )
}
fn find_current(
    matches: impl Fn(&str, &str) -> bool,
    cancel: Option<&WifiJoinCancellation>,
) -> Result<Option<WifiHotspotInfo>> {
    let rows = command::nm_join(
        &[
            "--fields",
            "IN-USE,BSSID,FREQ,SIGNAL,DEVICE,SSID",
            "device",
            "wifi",
            "list",
            "--rescan",
            "no",
        ],
        Duration::from_secs(5),
        None,
        cancel,
    )?;
    select_current(&rows, matches, |ssid, name, radio| {
        let mut info = link_info(ssid, name, cancel)?;
        info.radio = radio;
        Ok(info)
    })
}

fn select_current<T>(
    rows: &str,
    matches: impl Fn(&str, &str) -> bool,
    describe: impl Fn(String, &str, WifiRadioInfo) -> Result<T>,
) -> Result<Option<T>> {
    let mut ambiguous = false;
    for active in rows.lines().filter_map(|row| row.strip_prefix("*:")) {
        let Some((radio, rest)) = active_radio_row(active) else {
            ambiguous = true;
            continue;
        };
        let Some((name, ssid)) = rest.split_once(':') else {
            ambiguous = true;
            continue;
        };
        if matches!(name, "" | "--") {
            ambiguous = true;
            continue;
        }
        let ssid = if ssid == "--" { "" } else { ssid };
        if matches(name, ssid) {
            return describe(ssid.into(), name, radio).map(Some);
        }
    }
    if ambiguous {
        return Err(Error::new(
            ErrorCode::NotFound,
            "Active Wi-Fi identity is unavailable",
        ));
    }
    Ok(None)
}
pub(super) fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    let ssid = match &cfg.ssid {
        SsidMatch::Exact(s) => s.clone(),
        SsidMatch::Prefix(_) => {
            scan_join(cfg.timeout, cfg.cancellation.as_ref())?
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
    let cleanup_timeout = cfg.timeout.max(Duration::from_secs(2));
    if let Err(e) = command::nm_join(&args, cfg.timeout, None, cfg.cancellation.as_ref()) {
        // NetworkManager can commit the profile before nmcli returns.
        if matches!(e.code(), ErrorCode::Cancelled | ErrorCode::Timeout) {
            let _ = nm(
                &["connection", "delete", "id", &profile],
                cleanup_timeout,
                None,
            );
        }
        return Err(e);
    }
    let activate = || {
        command::nm_join(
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
            cfg.cancellation.as_ref(),
        )?;
        let name = command::nm_join(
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
            cfg.cancellation.as_ref(),
        )?;
        find_current(
            |iface, observed| iface == name.trim() && observed == ssid,
            cfg.cancellation.as_ref(),
        )?
        .ok_or_else(|| {
            Error::new(
                ErrorCode::NotFound,
                "Selected interface has no matching association",
            )
        })
    };
    match activate() {
        Ok(details) => Ok(WifiHotspotSession::new(details, move || {
            if cfg.join_once {
                nm(
                    &["connection", "delete", "id", &profile],
                    cleanup_timeout,
                    None,
                )?;
            }
            Ok(())
        })),
        Err(e) => {
            let _ = nm(
                &["connection", "delete", "id", &profile],
                cleanup_timeout,
                None,
            );
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_security_and_radio() -> Result<()> {
        use WifiSecurity::*;
        for (flags, expected) in [
            ("", Open),
            ("--", Open),
            ("WPA2", Wpa2Personal),
            ("WPA2 WPA3", Wpa3Personal),
            ("WEP", Unsupported),
            ("WPA2 802.1X", Unsupported),
            ("WPA3 802.1X", Unsupported),
            ("RSN EAP", Unsupported),
            ("OWE", Unsupported),
            ("WPA2 unknown", Unsupported),
        ] {
            let ap = access_point(&format!("11:22:33:44:55:66:2412 MHz:70:{flags}:Lab:AP"))
                .ok_or_else(|| Error::new(ErrorCode::Internal, "Invalid scan row"))?;
            assert_eq!(ap.security, expected);
            assert_eq!(ap.ssid, "Lab:AP");
            assert_eq!(ap.radio.frequency_mhz, Some(2412));
            assert_eq!(ap.radio.rssi_dbm, Some(-65));
        }
        Ok(())
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;

    #[test]
    fn hotspot_active_rows_without_readable_identity_are_not_loss() {
        let read = |rows| {
            select_current(
                rows,
                |device, _| device == "wlan0",
                |ssid, _, radio| Ok((ssid, radio.bssid)),
            )
        };
        assert_eq!(read("").unwrap(), None);
        for rows in [
            "*:--:::--:Printer",
            "*:--::::Printer",
            "*:--:::wlan0",
            "*:--",
        ] {
            assert_eq!(read(rows).unwrap_err().code(), ErrorCode::NotFound);
        }
        assert_eq!(
            read("*:--:::--:Printer\n*:--:::wlan0:--").unwrap(),
            Some((String::new(), None))
        );
    }
}
