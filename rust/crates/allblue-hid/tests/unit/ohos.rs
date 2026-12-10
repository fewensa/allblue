use super::*;
use allblue_pal::ohos::testing::{idle, install, Response};
use allblue_pal::ohos::Op;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

#[test]
fn hid_control_fallback_interrupt_reports_and_exclusive_interfaces() -> HidResult<()> {
    static CLAIM_ERROR: AtomicUsize = AtomicUsize::new(2);
    static INTERRUPT: AtomicBool = AtomicBool::new(false);
    static INPUT: AtomicBool = AtomicBool::new(false);
    static DESCRIPTOR_LIMIT: AtomicUsize = AtomicUsize::new(0);
    static CONTROL_WRITES: AtomicUsize = AtomicUsize::new(0);
    static INTERRUPT_WRITES: AtomicUsize = AtomicUsize::new(0);
    static RELEASES: AtomicUsize = AtomicUsize::new(0);
    static CLOSES: AtomicUsize = AtomicUsize::new(0);
    const DESCRIPTOR: &[u8] = &[
        0x05, 1, 0x09, 2, 0xa1, 1, 0x75, 8, 0x95, 3, 0x81, 2, 0x91, 2, 0xb1, 2, 0xc0,
    ];
    install(|call| {
        match call.request.operation {
        n if n == Op::Probe as u32 => Response::value(if INTERRUPT.load(SeqCst) { CAP_USB_INTERRUPT } else { 0 }),
        n if n == Op::UsbList as u32 => Response::bytes(br#"[{"id":"hid","name":"Device\u0000pad","vid":31,"pid":41,"interfaces":[{"number":0,"alternate":0,"class":3,"endpoints":[{"address":1,"kind":3,"max_packet_size":8},{"address":129,"kind":3,"max_packet_size":8}]}]}]"#.to_vec()),
        n if n == Op::UsbRight as u32 || n == Op::Cancel as u32 => Response::default(),
        n if n == Op::UsbConnect as u32 => Response::value(31),
        n if n == Op::UsbClaim as u32 => match CLAIM_ERROR.load(SeqCst) {
            2 => Response::error(ErrorCode::Busy),
            1 => Response::error(ErrorCode::Permission),
            _ => Response::default(),
        },
        n if n == Op::UsbControl as u32 => match (call.request.arg1, call.request.arg2) {
            (6, 0x2200) => {
                DESCRIPTOR_LIMIT.store(call.request.read_limit, SeqCst);
                Response::bytes(DESCRIPTOR.to_vec())
            }
            (1, 0x0100) => Response::bytes(b"ctl".to_vec()),
            (1, 0x0300) => Response::bytes(b"get".to_vec()),
            (9, _) => {
                CONTROL_WRITES.fetch_add(1, SeqCst);
                Response::value(call.bytes.len() as i64)
            }
            _ => Response::error(ErrorCode::Unsupported),
        },
        n if n == Op::UsbInterrupt as u32 && call.request.arg0 == 1 => {
            INTERRUPT_WRITES.fetch_add(1, SeqCst);
            Response::value(call.bytes.len() as i64)
        }
        n if n == Op::UsbInterrupt as u32 && call.request.arg0 == 129 => {
            if INPUT.swap(true, SeqCst) { idle() } else { Response::bytes(b"int".to_vec()) }
        }
        n if n == Op::UsbRelease as u32 => {
            RELEASES.fetch_add(1, SeqCst);
            Response::default()
        }
        n if n == Op::Close as u32 => {
            CLOSES.fetch_add(1, SeqCst);
            Response::default()
        }
        _ => Response::error(ErrorCode::Unsupported),
    }
    });
    let list = devices()?;
    assert_eq!(list[0].product.as_deref(), Some("Device"));
    let reports = || Reports::new(crate::report_queue::CAPACITY);
    let mut transient = false;
    assert_eq!(
        open(&list[0], reports(), &mut transient)
            .err()
            .map(|e| e.code),
        Some(HidErrorCode::Busy)
    );
    assert!(transient);
    CLAIM_ERROR.store(1, SeqCst);
    assert_eq!(
        open(&list[0], reports(), &mut transient)
            .err()
            .map(|e| e.code),
        Some(HidErrorCode::Permission)
    );
    assert!(!transient);

    CLAIM_ERROR.store(0, SeqCst);
    let device = open(&list[0], reports(), &mut transient)?;
    assert_eq!(DESCRIPTOR_LIMIT.load(SeqCst), 4096);
    let mut bytes = [0; 3];
    let (_, n) = device.read_input_report(&mut bytes, Some(COMMAND_TIMEOUT))?;
    assert_eq!(n, 3);
    assert_eq!(&bytes, b"ctl");
    assert_eq!(device.write_output_report(0, b"out")?, 3);
    device.send_feature_report(0, b"set")?;
    assert_eq!(device.get_feature_report(0, &mut bytes)?, 3);
    assert_eq!(&bytes, b"get");
    device.close()?;
    assert_eq!(CONTROL_WRITES.load(SeqCst), 2);

    INTERRUPT.store(true, SeqCst);
    let device = open(&list[0], reports(), &mut transient)?;
    let (_, n) = device.read_input_report(&mut bytes, Some(COMMAND_TIMEOUT))?;
    assert_eq!(n, 3);
    assert_eq!(&bytes, b"int");
    assert_eq!(device.write_output_report(0, b"out")?, 3);
    device.close()?;
    assert_eq!(INTERRUPT_WRITES.load(SeqCst), 1);
    assert_eq!(RELEASES.load(SeqCst), 2);
    assert_eq!(CLOSES.load(SeqCst), 4);
    Ok(())
}
