use super::*;
use allblue_pal::ohos::testing::{install, Response};
use allblue_pal::ohos::ErrorCode as HostCode;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

#[test]
fn wifi_info_and_process_network_lease() -> Result<()> {
    static DENIED: AtomicBool = AtomicBool::new(false);
    static RELEASED: AtomicUsize = AtomicUsize::new(0);
    install(|call| {
        match call.request.operation {
        n if n == Op::NetWifiInfo as u32 && DENIED.load(SeqCst) => Response::error(HostCode::Permission),
        n if n == Op::NetWifiInfo as u32 => Response::bytes(br#"{"ssid":"Device\u0000padding","local_ip":"127.0.0.1","network_handle":101,"frequency_mhz":2412}"#.to_vec()),
        n if n == Op::NetBindProcess as u32 && call.request.arg3 == 101 => Response::value(71),
        n if n == Op::NetUnbindProcess as u32 && call.request.handle == 71 => {
            RELEASED.fetch_add(1, SeqCst);
            Response::default()
        }
        _ => Response::error(HostCode::Unsupported),
    }
    });
    let info = current()?
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "Missing mock Wi-Fi association"))?;
    assert_eq!(info.ssid, "Device");
    assert_eq!(info.local_ip.to_string(), "127.0.0.1");
    assert_eq!(info.binding.android_network_handle, Some(101));
    assert!(matching(&SsidMatch::Exact(info.ssid.clone()))?.is_some());
    assert!(selected(&info, &WifiJoinCancellation::default())?.is_some());
    let lease = process_binding(&info.binding)?;
    lease.close()?;
    drop(lease);
    assert_eq!(RELEASED.load(SeqCst), 1);
    assert_eq!(
        scan(COMMAND_TIMEOUT).err().map(|e| e.code()),
        Some(ErrorCode::Unsupported)
    );
    assert_eq!(
        connect(WifiHotspotConfig::new(SsidMatch::Exact(info.ssid)))
            .err()
            .map(|e| e.code()),
        Some(ErrorCode::Unsupported)
    );
    DENIED.store(true, SeqCst);
    assert_eq!(
        current().err().map(|e| e.code()),
        Some(ErrorCode::Permission)
    );
    Ok(())
}
