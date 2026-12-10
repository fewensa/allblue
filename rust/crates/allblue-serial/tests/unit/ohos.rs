use super::*;
use allblue_pal::ohos::testing::{idle, install, Response};
use allblue_pal::ohos::ErrorCode as HostCode;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

#[test]
fn cdc_acm_and_runtime_native_serial() -> Result<()> {
    static NATIVE: AtomicBool = AtomicBool::new(false);
    static REPORTED: AtomicBool = AtomicBool::new(false);
    static CONTROL: AtomicUsize = AtomicUsize::new(0);
    static RELEASE: AtomicUsize = AtomicUsize::new(0);
    static CLOSE: AtomicUsize = AtomicUsize::new(0);
    install(|call| {
        match call.request.operation {
        n if n == Op::Probe as u32 => Response::value(if NATIVE.load(SeqCst) { CAP_USB | CAP_NATIVE_SERIAL } else { CAP_USB }),
        n if n == Op::UsbList as u32 => Response::bytes(br#"[{"id":"cdc","name":"Board\u0000pad","vid":123,"pid":456,"interfaces":[{"number":0,"alternate":0,"class":2,"subclass":2,"endpoints":[]},{"number":1,"alternate":0,"class":10,"endpoints":[{"address":2,"kind":2,"max_packet_size":64},{"address":129,"kind":2,"max_packet_size":64}]}]}]"#.to_vec()),
        n if n == Op::UsbRight as u32 && call.text == "cdc" => Response::default(),
        n if n == Op::UsbConnect as u32 => Response::value(21),
        n if n == Op::UsbClaim as u32 || n == Op::Cancel as u32 => Response::default(),
        n if n == Op::UsbControl as u32 && call.request.arg1 == 0x20 => {
            if call.bytes == [0x00, 0xc2, 0x01, 0x00, 0, 0, 8] {
                CONTROL.fetch_add(1, SeqCst);
                Response::value(7)
            } else {
                Response::error(HostCode::InvalidArg)
            }
        }
        n if n == Op::UsbControl as u32 && call.request.arg1 == 0x22 => Response::value(0),
        n if n == Op::UsbBulk as u32 && call.request.arg0 == 2 => Response::value(call.bytes.len() as i64),
        n if n == Op::UsbBulk as u32 => {
            if REPORTED.swap(true, SeqCst) { idle() } else { Response::bytes(b"usb".to_vec()) }
        }
        n if n == Op::SerialList as u32 => Response::bytes(br#"[{"id":"port","name":"UART"}]"#.to_vec()),
        n if n == Op::SerialOpen as u32 && call.text == "port" && call.request.arg0 == 115_200 => Response::value(22),
        n if n == Op::SerialRead as u32 => {
            if REPORTED.swap(true, SeqCst) { idle() } else { Response::bytes(b"tty".to_vec()) }
        }
        n if n == Op::SerialWrite as u32 => Response::value(call.bytes.len() as i64),
        n if n == Op::UsbRelease as u32 => {
            RELEASE.fetch_add(1, SeqCst);
            Response::default()
        }
        n if n == Op::Close as u32 => {
            CLOSE.fetch_add(1, SeqCst);
            Response::default()
        }
        _ => Response::error(HostCode::Unsupported),
    }
    });
    let usb_list = OhosSerialBackend.list_ports()?;
    assert_eq!(usb_list.len(), 1);
    assert_eq!(usb_list[0].name.as_deref(), Some("Board"));
    let channel = open(SerialEndpoint::new(&usb_list[0].id), None)?;
    channel.write(b"data", allblue_core::WriteMode::SinglePacket)?;
    let mut bytes = [0; 3];
    channel.read_exact(&mut bytes, COMMAND_TIMEOUT)?;
    assert_eq!(&bytes, b"usb");
    channel.close()?;
    assert_eq!(CONTROL.load(SeqCst), 1);
    assert_eq!(RELEASE.load(SeqCst), 2);

    REPORTED.store(false, SeqCst);
    NATIVE.store(true, SeqCst);
    let list = OhosSerialBackend.list_ports()?;
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "ohos-serial:port");
    let channel = open(SerialEndpoint::new(&list[0].id), None)?;
    channel.write(b"data", allblue_core::WriteMode::SinglePacket)?;
    channel.read_exact(&mut bytes, COMMAND_TIMEOUT)?;
    assert_eq!(&bytes, b"tty");
    channel.close()?;
    assert_eq!(CLOSE.load(SeqCst), 2);
    Ok(())
}
