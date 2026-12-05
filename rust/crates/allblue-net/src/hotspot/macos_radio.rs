use crate::hotspot::{types::info, *};
use crate::NetworkBinding;
use allblue_core::{Error, ErrorCode, Result};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSSet, NSString};
use std::{ptr, time::Duration};
#[link(name = "CoreWLAN", kind = "framework")]
extern "C" {}
fn iface() -> Result<Retained<AnyObject>> {
    // SAFETY: CoreWLAN declares these zero-argument object properties.
    unsafe {
        let client: Retained<AnyObject> = msg_send![class!(CWWiFiClient), sharedWiFiClient];
        let iface: Option<Retained<AnyObject>> = msg_send![&*client, interface];
        iface.ok_or_else(|| Error::new(ErrorCode::NotFound, "No Wi-Fi interface"))
    }
}
fn networks(iface: &AnyObject) -> Result<Retained<NSSet<AnyObject>>> {
    // SAFETY: nil SSID requests all visible networks and the optional NSError slot is null.
    let set: Option<Retained<NSSet<AnyObject>>> = unsafe {
        msg_send![iface,scanForNetworksWithSSID:ptr::null::<AnyObject>(),error:ptr::null_mut::<*mut AnyObject>()]
    };
    set.ok_or_else(|| {
        Error::new(
            ErrorCode::Permission,
            "Wi-Fi scan unavailable; check location access",
        )
    })
}
fn name(o: &AnyObject) -> Option<String> {
    // SAFETY: both CWInterface and CWNetwork have an optional NSString ssid property.
    let s: Option<Retained<NSString>> = unsafe { msg_send![o, ssid] };
    s.map(|v| v.to_string())
}
fn radio(o: &AnyObject) -> WifiRadioInfo {
    // SAFETY: CWNetwork and CWInterface both expose bssid, rssiValue and wlanChannel.
    unsafe {
        let bssid: Option<Retained<NSString>> = msg_send![o, bssid];
        let rssi: isize = msg_send![o, rssiValue];
        let channel: Option<Retained<AnyObject>> = msg_send![o, wlanChannel];
        let frequency_mhz = channel.and_then(|c| {
            let number: usize = msg_send![&*c, channelNumber];
            let band: isize = msg_send![&*c, channelBand];
            match (band, u32::try_from(number).ok()?) {
                (1, 14) => Some(2484),
                (1, n @ 1..=13) => Some(2407 + n * 5),
                (2, n @ 182..=196) => Some(4000 + n * 5),
                (2, n @ 1..=181) => Some(5000 + n * 5),
                (3, 2) => Some(5935),
                (3, n @ 1..=233) => Some(5950 + n * 5),
                _ => None,
            }
        });
        WifiRadioInfo {
            bssid: bssid.map(|s| s.to_string()),
            rssi_dbm: i16::try_from(rssi).ok().filter(|v| *v < 0),
            frequency_mhz,
            seen_timestamp_ms: None,
        }
    }
}

fn security(o: &AnyObject) -> WifiSecurity {
    for (kind, s) in [
        (13isize, WifiSecurity::Wpa3Personal), // WPA3 transition
        (11, WifiSecurity::Wpa3Personal),
        (2, WifiSecurity::Wpa2Personal),
        (3, WifiSecurity::Wpa2Personal),
        (4, WifiSecurity::Wpa2Personal),
        (0, WifiSecurity::Open),
    ] {
        // SAFETY: CWNetwork supportsSecurity: accepts a CWSecurity NSInteger.
        if unsafe { msg_send![o,supportsSecurity:kind] } {
            return s;
        }
    }
    WifiSecurity::Unsupported
}
pub(crate) fn scan(_: Duration) -> Result<Vec<WifiAccessPoint>> {
    let iface = iface()?;
    Ok(networks(&iface)?
        .iter()
        .filter_map(|n| {
            Some(WifiAccessPoint {
                ssid: name(&n)?,
                radio: radio(&n),
                security: security(&n),
            })
        })
        .collect())
}
pub(crate) fn current() -> Result<Option<WifiHotspotInfo>> {
    current_on(&*iface()?)
}
pub(crate) fn matching(pattern: &SsidMatch) -> Result<Option<WifiHotspotInfo>> {
    // SAFETY: CWWiFiClient exposes the host's available CoreWLAN interfaces.
    let interfaces: Option<Retained<objc2_foundation::NSArray<AnyObject>>> = unsafe {
        let client: Retained<AnyObject> = msg_send![class!(CWWiFiClient), sharedWiFiClient];
        msg_send![&*client, interfaces]
    };
    if let Some(interfaces) = interfaces {
        for iface in interfaces.iter() {
            if name(&iface).is_some_and(|ssid| pattern.matches(&ssid)) {
                return current_on(&iface);
            }
        }
    }
    Ok(None)
}
pub(crate) fn selected(
    info: &WifiHotspotInfo,
    _: &WifiJoinCancellation,
) -> Result<Option<WifiHotspotInfo>> {
    let name = info
        .binding
        .interface_name
        .as_deref()
        .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Missing Wi-Fi interface"))?;
    let iface = named_iface(name);
    match iface {
        Some(i) => {
            let current = current_on(&i)?;
            if current.is_none()
                && crate::discovery::interfaces::active()
                    .map_err(crate::socket_sys::error)?
                    .iter()
                    .any(|i| i.matches(&info.binding))
            {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    "Current Wi-Fi identity is unavailable",
                ));
            }
            Ok(current)
        }
        None => Ok(None),
    }
}
fn named_iface(name: &str) -> Option<Retained<AnyObject>> {
    let name = NSString::from_str(name);
    // SAFETY: interfaceWithName: accepts the BSD interface name and returns an optional CWInterface.
    unsafe {
        let client: Retained<AnyObject> = msg_send![class!(CWWiFiClient), sharedWiFiClient];
        msg_send![&*client, interfaceWithName:&*name]
    }
}
fn current_on(iface: &AnyObject) -> Result<Option<WifiHotspotInfo>> {
    let Some(ssid) = name(iface) else {
        return Ok(None);
    };
    // SAFETY: interfaceName returns the BSD interface's NSString.
    let n: Retained<NSString> = unsafe { msg_send![iface, interfaceName] };
    info(
        ssid,
        NetworkBinding {
            interface_name: Some(n.to_string()),
            ..Default::default()
        },
    )
    .map(|mut link| {
        link.radio = radio(iface);
        Some(link)
    })
}
pub(crate) fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    let Some(token) = cfg.cancellation.clone() else {
        return associate(cfg);
    };
    // CoreWLAN can block inside its synchronous scan and association calls.
    // Keep ownership on the worker so a late association is cleaned up there.
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    std::thread::Builder::new()
        .spawn(move || {
            let session = associate(cfg);
            if let Err(std::sync::mpsc::SendError(Ok(session))) = tx.send(session) {
                if let Ok(iface) = iface() {
                    if name(&iface).as_deref() == Some(&session.info().ssid) {
                        // SAFETY: this association completed after its caller cancelled.
                        let (): () = unsafe { msg_send![&*iface, disassociate] };
                    }
                }
            }
        })
        .map_err(crate::socket_sys::error)?;
    loop {
        token.check()?;
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(result) => return result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => (),
            Err(_) => return Err(Error::disconnected()),
        }
    }
}
pub(crate) fn associate(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    let iface = iface()?;
    let set = networks(&iface)?;
    let net = set
        .iter()
        .find(|n| name(n).is_some_and(|s| cfg.ssid.matches(&s)) && security(n) == cfg.security)
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "No matching access point"))?;
    if let Some(c) = &cfg.cancellation {
        c.check()?;
    }
    let key = cfg.passphrase.as_deref().map(NSString::from_str);
    // SAFETY: CWInterface accepts a CWNetwork, nullable password and optional NSError output.
    let ok: bool = unsafe {
        msg_send![&*iface,associateToNetwork:&*net,password:key.as_deref(),error:ptr::null_mut::<*mut AnyObject>()]
    };
    if !ok {
        return Err(Error::new(
            ErrorCode::Permission,
            "Wi-Fi association failed",
        ));
    }
    let start = std::time::Instant::now();
    while start.elapsed() < cfg.timeout {
        if let Some(err) = cfg.cancellation.as_ref().and_then(|c| c.check().err()) {
            if name(&iface).is_some_and(|name| cfg.ssid.matches(&name)) {
                // SAFETY: the interface is associated with the cancelled target.
                let (): () = unsafe { msg_send![&*iface, disassociate] };
            }
            return Err(err);
        }
        if let Ok(Some(details)) = current_on(&iface) {
            if cfg.ssid.matches(&details.ssid) {
                let joined = details.clone();
                return Ok(WifiHotspotSession::new(details, move || {
                    let Some(iface) = joined
                        .binding
                        .interface_name
                        .as_deref()
                        .and_then(named_iface)
                    else {
                        return Ok(());
                    };
                    if cfg.join_once
                        && name(&iface).as_ref() == Some(&joined.ssid)
                        && radio(&iface).bssid == joined.bssid
                    {
                        // SAFETY: disassociate is a void method on the selected CWInterface.
                        let (): () = unsafe { msg_send![&*iface, disassociate] };
                    }
                    Ok(())
                }));
            }
        }
        std::thread::sleep(Duration::from_millis(50))
    }
    Err(Error::timeout())
}
