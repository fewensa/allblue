use super::*;
use allblue_pal::ohos::testing::{idle, install, wait_until, Response};
use allblue_pal::ohos::{ErrorCode as HostCode, Op, COMMAND_TIMEOUT};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

#[test]
fn usb_permission_bulk_link_loss_and_release() -> Result<()> {
    static CLAIM_FAILS: AtomicBool = AtomicBool::new(true);
    static WRITTEN: AtomicBool = AtomicBool::new(false);
    static READS: AtomicUsize = AtomicUsize::new(0);
    static RELEASED: AtomicUsize = AtomicUsize::new(0);
    static CLOSED: AtomicUsize = AtomicUsize::new(0);
    install(|call| {
        match call.request.operation {
        n if n == Op::UsbList as u32 => Response::bytes(br#"[{"id":"usb","vid":123,"pid":456,"name":"Printer\u0000pad","interfaces":[{"number":1,"alternate":0,"class":7,"endpoints":[{"address":2,"kind":2,"max_packet_size":64},{"address":129,"kind":2,"max_packet_size":64}]}]}]"#.to_vec()),
        n if n == Op::UsbRight as u32 && call.text == "denied" => Response::error(HostCode::Permission),
        n if n == Op::UsbRight as u32 => Response::default(),
        n if n == Op::UsbConnect as u32 => Response::value(13),
        n if n == Op::UsbClaim as u32 && CLAIM_FAILS.swap(false, SeqCst) => Response::error(HostCode::Busy),
        n if n == Op::UsbClaim as u32 && call.request.arg0 == 1 => Response::default(),
        n if n == Op::UsbBulk as u32 && call.request.arg0 == 2 => {
            WRITTEN.store(true, SeqCst);
            Response::value(call.bytes.len() as i64)
        }
        n if n == Op::UsbBulk as u32 && WRITTEN.load(SeqCst) => {
            if READS.fetch_add(1, SeqCst) == 0 {
                Response::bytes(b"bulk".to_vec())
            } else {
                Response::error(HostCode::Disconnected)
            }
        }
        n if n == Op::UsbBulk as u32 => idle(),
        n if n == Op::Cancel as u32 => Response::default(),
        n if n == Op::UsbRelease as u32 => {
            RELEASED.fetch_add(1, SeqCst);
            Response::default()
        }
        n if n == Op::Close as u32 => {
            CLOSED.fetch_add(1, SeqCst);
            Response::default()
        }
        _ => Response::error(HostCode::Unsupported),
    }
    });
    assert_eq!(
        right("denied", true, COMMAND_TIMEOUT)
            .err()
            .map(|e| e.code()),
        Some(HostCode::Permission)
    );
    assert_eq!(
        OhosUsbBackend.devices()?[0].name.as_deref(),
        Some("Printer")
    );
    let endpoint = UsbEndpoint::default_for(123, 456);
    let failed = crate::driver::UsbChannelDriver::open(&OhosUsbBackend, endpoint.clone());
    assert_eq!(failed.err().map(|e| e.code()), Some(ErrorCode::Busy));
    assert_eq!(CLOSED.load(SeqCst), 1);
    assert_eq!(RELEASED.load(SeqCst), 0);
    let channel = crate::driver::UsbChannelDriver::open(&OhosUsbBackend, endpoint)?;
    channel.write(b"print", allblue_core::WriteMode::SinglePacket)?;
    let mut bytes = [0; 4];
    channel.read_exact(&mut bytes, COMMAND_TIMEOUT)?;
    assert_eq!(&bytes, b"bulk");
    wait_until(|| CLOSED.load(SeqCst) == 2);
    assert_eq!(
        channel.disconnect_reason().map(|r| r.kind),
        Some(DisconnectKind::DeviceRemoved)
    );
    assert_eq!(RELEASED.load(SeqCst), 1);
    Ok(())
}
