use super::*;
use allblue_pal::ohos::testing::{idle, install, wait_until, Response};
use allblue_pal::ohos::ErrorCode as HostCode;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[test]
fn host_advertisements_gatt_write_mtu_517_notification_and_link_loss() -> Result<()> {
    static WRITES: AtomicUsize = AtomicUsize::new(0);
    static NOTIFICATIONS: AtomicUsize = AtomicUsize::new(0);
    static CLOSED: AtomicUsize = AtomicUsize::new(0);
    const NOTIFICATION: [u8; 514] = [0x5a; 514];
    let svc = Uuid::assigned(0xff00);
    let tx = Uuid::assigned(0xff01);
    let rx = Uuid::assigned(0xff02);

    let ad = br#"{"id":"peer","name":"Printer\u0000padding","local_name":"Label\u0000padding","manufacturer_data":[[1,[1,2]]],"service_uuids":["0000ff00-0000-1000-8000-00805f9b34fb"]}"#;
    install(move |call| {
        match call.request.operation {
        n if n == Op::BleState as u32 => Response::value(4),
        n if n == Op::BleList as u32 => Response::bytes([&b"["[..], ad, b"]"].concat()),
        n if n == Op::BleConnect as u32 && call.text == "peer" => Response::value(7),
        n if n == Op::BleMtu as u32 => Response::value(517),
        n if n == Op::BleServices as u32 => Response::bytes(format!(
            r#"[{{"uuid":"{svc}","characteristics":[{{"uuid":"{tx}","write":true}},{{"uuid":"{rx}","notify":true}}]}}]"#
        ).into_bytes()),
        n if n == Op::BleSubscribe as u32 && call.request.uuid == rx.0.to_be_bytes() => Response::default(),
        n if n == Op::BleRead as u32 => Response::bytes(b"read".to_vec()),
        n if n == Op::BleWrite as u32 && call.request.flags == 1 => {
            WRITES.fetch_add(1, SeqCst);
            Response::value(call.bytes.len() as i64)
        }
        n if n == Op::BleNotifyNext as u32 && WRITES.load(SeqCst) != 0 => {
            if NOTIFICATIONS.fetch_add(1, SeqCst) == 0 {
                Response::notification(rx.0.to_be_bytes(), NOTIFICATION.to_vec())
            } else {
                Response::error(HostCode::Disconnected)
            }
        }
        n if n == Op::BleNotifyNext as u32 => idle(),
        n if n == Op::Close as u32 => {
            CLOSED.fetch_add(1, SeqCst);
            Response::default()
        }
        _ => Response::error(HostCode::Unsupported),
    }
    });
    let backend = default_backend();
    assert_eq!(backend.adapter_state()?, BleAdapterState::On);
    let devices = backend.devices()?;
    assert_eq!(devices[0].name.as_deref(), Some("Printer"));
    assert_eq!(devices[0].detail.local_name.as_deref(), Some("Label"));
    assert_eq!(devices[0].detail.manufacturer_data, [(1, vec![1, 2])]);

    let connection = backend.connect("peer", COMMAND_TIMEOUT)?;
    assert_eq!(connection.negotiated_mtu(), 517);
    assert_eq!(
        connection.read_characteristic(svc, rx, COMMAND_TIMEOUT)?,
        b"read"
    );
    connection.close()?;

    let mut ep = crate::BleEndpoint::new("peer");
    ep.service_uuid = Some(svc);
    ep.notify_uuid = Some(rx);
    ep.write_property = WritePropertyMode::WithResponse;
    let channel = crate::driver::BleChannelDriver::open(&backend, ep)?;
    assert_eq!(
        channel.write_report(b"request", allblue_core::WriteMode::SinglePacket)?,
        7
    );
    let mut bytes = [0; 514];
    channel.read_exact(&mut bytes, COMMAND_TIMEOUT)?;
    assert_eq!(bytes, NOTIFICATION);
    wait_until(|| channel.disconnect_reason().is_some());
    assert_eq!(
        channel.disconnect_reason().map(|r| r.kind),
        Some(DisconnectKind::BluetoothLinkLost)
    );
    wait_until(|| CLOSED.load(SeqCst) == 2);
    Ok(())
}
