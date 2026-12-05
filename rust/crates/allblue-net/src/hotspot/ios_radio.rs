use crate::hotspot::{types::info, *};
use allblue_core::{Error, ErrorCode, Result};
use block2::RcBlock;
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSArray, NSString, NSThread};
use std::{sync::mpsc, time::Duration};
#[link(name = "NetworkExtension", kind = "framework")]
extern "C" {
    static NEHotspotConfigurationErrorDomain: &'static NSString;
}
#[link(name = "SystemConfiguration", kind = "framework")]
extern "C" {
    fn CNCopySupportedInterfaces() -> *mut NSArray<NSString>;
}
pub(crate) fn scan(_: Duration) -> Result<Vec<WifiAccessPoint>> {
    Err(Error::new(
        ErrorCode::Unsupported,
        "iOS does not expose nearby access-point scans",
    ))
}
fn wait<T>(
    rx: &mpsc::Receiver<T>,
    timeout: Duration,
    cancel: Option<&WifiJoinCancellation>,
) -> Result<T> {
    let start = std::time::Instant::now();
    loop {
        if let Some(token) = cancel {
            token.check()?;
        }
        let left = timeout
            .checked_sub(start.elapsed())
            .ok_or_else(Error::timeout)?;
        let slice = if cancel.is_some() {
            left.min(Duration::from_millis(25))
        } else {
            left
        };
        match rx.recv_timeout(slice) {
            Ok(value) => return Ok(value),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err(Error::disconnected()),
        }
    }
}
fn current_with(
    timeout: Duration,
    cancel: Option<&WifiJoinCancellation>,
) -> Result<Option<WifiHotspotInfo>> {
    if NSThread::isMainThread_class() {
        return Err(Error::new(
            ErrorCode::Busy,
            "Read the current Wi-Fi network from a background thread",
        ));
    }
    let class = AnyClass::get(c"NEHotspotNetwork")
        .ok_or_else(|| Error::new(ErrorCode::Unsupported, "Current network requires iOS 14"))?;
    // SAFETY: class objects respond to respondsToSelector:.
    let available: bool = unsafe {
        msg_send![class,respondsToSelector:objc2::sel!(fetchCurrentWithCompletionHandler:)]
    };
    if !available {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "Current network requires iOS 14",
        ));
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let callback = RcBlock::new(move |network: *mut AnyObject| {
        // SAFETY: the framework retains the optional network during this callback.
        let ssid = unsafe {
            network.as_ref().and_then(|n| {
                let s: Option<Retained<NSString>> = msg_send![n, SSID];
                let bssid: Option<Retained<NSString>> = msg_send![n, BSSID];
                s.map(|s| (s.to_string(), bssid.map(|b| b.to_string())))
            })
        };
        let _ = tx.send(ssid);
    });
    // SAFETY: the framework copies the escaping block with the declared callback signature.
    let (): () = unsafe { msg_send![class,fetchCurrentWithCompletionHandler:&*callback] };
    let Some((ssid, bssid)) = wait(&rx, timeout, cancel)? else {
        return Ok(None);
    };
    // SAFETY: Copy returns an owned CFArray of CFString, toll-free bridged to NSArray.
    let names = unsafe { Retained::from_raw(CNCopySupportedInterfaces()) }
        .ok_or_else(|| Error::new(ErrorCode::Permission, "Wi-Fi information unavailable"))?;
    for n in names.iter() {
        match info(
            ssid.clone(),
            crate::NetworkBinding {
                interface_name: Some(n.to_string()),
                ..Default::default()
            },
        ) {
            Ok(mut link) => {
                link.radio.bssid = bssid;
                return Ok(Some(link));
            }
            Err(e) if e.code() == ErrorCode::Permission => return Err(e),
            Err(_) => continue,
        }
    }
    Ok(None)
}
pub(crate) fn current() -> Result<Option<WifiHotspotInfo>> {
    current_with(Duration::from_secs(5), None)
}
pub(crate) fn matching(pattern: &SsidMatch) -> Result<Option<WifiHotspotInfo>> {
    Ok(current()?.filter(|link| pattern.matches(&link.ssid)))
}
pub(crate) fn selected(
    original: &WifiHotspotInfo,
    cancel: &WifiJoinCancellation,
) -> Result<Option<WifiHotspotInfo>> {
    if let Some(network) = current_with(Duration::from_secs(5), Some(cancel))? {
        return Ok(Some(network));
    }
    // A nil NEHotspotNetwork can also indicate revoked location access. Only
    // report loss if the bound interface/address has independently disappeared.
    let interfaces = crate::discovery::interfaces::active().map_err(crate::socket_sys::error)?;
    if interfaces.iter().any(|i| i.matches(&original.binding)) {
        Err(Error::new(
            ErrorCode::NotFound,
            "Current Wi-Fi identity is unavailable",
        ))
    } else {
        Ok(None)
    }
}
fn remove(ssid: &str) {
    let text = NSString::from_str(ssid);
    // SAFETY: removeConfigurationForSSID: takes an NSString on the shared manager.
    unsafe {
        let mgr: Retained<AnyObject> =
            msg_send![class!(NEHotspotConfigurationManager), sharedManager];
        let (): () = msg_send![&*mgr,removeConfigurationForSSID:&*text];
    }
}
pub(crate) fn connect(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    apply(cfg, false)
}
pub(crate) fn associate(cfg: WifiHotspotConfig) -> Result<WifiHotspotSession> {
    apply(cfg, true)
}
fn apply(cfg: WifiHotspotConfig, settle: bool) -> Result<WifiHotspotSession> {
    if NSThread::isMainThread_class() {
        return Err(Error::new(
            ErrorCode::Busy,
            "Join Wi-Fi from a background thread",
        ));
    }
    let text = NSString::from_str(cfg.ssid.text());
    let key = cfg.passphrase.as_deref().map(NSString::from_str);
    // SAFETY: selectors correspond to Apple's exact and prefix initializers; the manager copies the configuration.
    let config: Retained<AnyObject> = unsafe {
        let obj: objc2::rc::Allocated<AnyObject> = msg_send![class!(NEHotspotConfiguration), alloc];
        match (&cfg.ssid, key) {
            (SsidMatch::Exact(_), None) => msg_send![obj,initWithSSID:&*text],
            (SsidMatch::Exact(_), Some(k)) => {
                msg_send![obj,initWithSSID:&*text,passphrase:&*k,isWEP:false]
            }
            (SsidMatch::Prefix(_), None) => msg_send![obj,initWithSSIDPrefix:&*text],
            (SsidMatch::Prefix(_), Some(k)) => {
                msg_send![obj,initWithSSIDPrefix:&*text,passphrase:&*k,isWEP:false]
            }
        }
    };
    let (tx, rx) = mpsc::sync_channel(1);
    let temporary = cfg.join_once;
    let target = cfg.ssid.text().to_owned();
    let callback = RcBlock::new(move |e: *mut AnyObject| {
        let result = if e.is_null() {
            Ok(true)
        } else {
            // SAFETY: the completion block receives a borrowed NSError.
            let (code, hotspot) = unsafe {
                let domain: Retained<NSString> = msg_send![&*e, domain];
                let code: isize = msg_send![&*e, code];
                (code, &*domain == NEHotspotConfigurationErrorDomain)
            };
            match (hotspot, code) {
                (true, 13) => Ok(false), // Already associated.
                _ => {
                    let kind = match (hotspot, code) {
                        (true, 7 | 10 | 14 | 16 | 17) => ErrorCode::Permission,
                        (true, 0..=6 | 15) => ErrorCode::InvalidArg,
                        (true, 9) => ErrorCode::Busy,
                        (true, 12) => ErrorCode::Unsupported,
                        _ => ErrorCode::Io,
                    };
                    Err(Error::new(kind, "Hotspot configuration rejected")
                        .with_os_error(code as i32))
                }
            }
        };
        let joined = matches!(result, Ok(true));
        if tx.send(result).is_err() && temporary && joined {
            remove(&target)
        }
    });
    // SAFETY: the selectors and block signature match NEHotspotConfigurationManager.
    unsafe {
        let (): () = msg_send![&*config,setJoinOnce:cfg.join_once];
        let mgr: Retained<AnyObject> =
            msg_send![class!(NEHotspotConfigurationManager), sharedManager];
        let (): () = msg_send![&*mgr,applyConfiguration:&*config,completionHandler:&*callback];
    }
    let start = std::time::Instant::now();
    let cancel = cfg.cancellation.as_ref();
    // A shared lease has independent waiter deadlines. Retain the radio until
    // this apply completes so late cleanup cannot remove a newer request.
    let joined_here = if settle {
        rx.recv().map_err(|_| Error::disconnected())??
    } else {
        wait(&rx, cfg.timeout, cancel)??
    };
    while let Some(left) = cfg.timeout.checked_sub(start.elapsed()) {
        if let Some(err) = cfg.cancellation.as_ref().and_then(|c| c.check().err()) {
            if joined_here {
                remove(cfg.ssid.text());
            }
            return Err(err);
        }
        if let Some(details) = current_with(left, cancel).inspect_err(|_| {
            if joined_here {
                remove(cfg.ssid.text());
            }
        })? {
            if cfg.ssid.matches(&details.ssid) {
                let joined = cfg.ssid.text().to_owned();
                return Ok(WifiHotspotSession::new(details, move || {
                    if temporary && joined_here {
                        remove(&joined)
                    }
                    Ok(())
                }));
            }
        }
        std::thread::sleep(Duration::from_millis(50))
    }
    if temporary && joined_here {
        remove(cfg.ssid.text())
    }
    Err(Error::timeout())
}
