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
fn security(o: &AnyObject) -> Option<WifiSecurity> {
    for (kind, s) in [
        (9isize, WifiSecurity::Wpa3Personal),
        (4, WifiSecurity::Wpa2Personal),
        (0, WifiSecurity::Open),
    ] {
        // SAFETY: CWNetwork supportsSecurity: accepts a CWSecurity NSInteger.
        if unsafe { msg_send![o,supportsSecurity:kind] } {
            return Some(s);
        }
    }
    None
}
pub(crate) fn scan(_: Duration) -> Result<Vec<WifiAccessPoint>> {
    let iface = iface()?;
    Ok(networks(&iface)?
        .iter()
        .filter_map(|n| {
            Some(WifiAccessPoint {
                ssid: name(&n)?,
                security: security(&n)?,
            })
        })
        .collect())
}
pub(crate) fn current() -> Result<Option<WifiHotspotInfo>> {
    let iface = iface()?;
    let Some(ssid) = name(&iface) else {
        return Ok(None);
    };
    // SAFETY: interfaceName returns the BSD interface's NSString.
    let n: Retained<NSString> = unsafe { msg_send![&*iface, interfaceName] };
    info(
        ssid,
        NetworkBinding {
            interface_name: Some(n.to_string()),
            ..Default::default()
        },
    )
    .map(Some)
}
pub(crate) fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    let iface = iface()?;
    let set = networks(&iface)?;
    let net = set
        .iter()
        .find(|n| {
            name(n).is_some_and(|s| cfg.ssid.matches(&s)) && security(n) == Some(cfg.security)
        })
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "No matching access point"))?;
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
        if let Ok(Some(details)) = current() {
            if cfg.ssid.matches(&details.ssid) {
                let joined = details.ssid.clone();
                return Ok(WifiHotspotSession::new(details, move || {
                    let iface = self::iface()?;
                    if cfg.join_once && name(&iface).as_ref() == Some(&joined) {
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
