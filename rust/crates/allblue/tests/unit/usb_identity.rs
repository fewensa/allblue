//! Use the normal public facade and channel with an in-process USB bus in unit tests.
use crate::{ALLBlue, ALLBlueDeviceExt, ErrorCode, Result, Transport, UsbDetail, WriteMode};
use allblue_usb::{
    backend::{MockUsbBackend, UsbInterface},
    UsbChannelDriver, UsbEndpoint, UsbTransportBackend,
};
use std::{sync::LazyLock, time::Duration};

static BUS: LazyLock<MockUsbBackend> = LazyLock::new(MockUsbBackend::default);
pub(crate) fn usb() -> Result<&'static dyn UsbTransportBackend> {
    Ok(&*BUS)
}
pub(crate) fn open_usb(endpoint: UsbEndpoint) -> Result<allblue_core::Channel> {
    UsbChannelDriver::open(&*BUS, endpoint)
}

#[test]
fn public_usb_selector_survives_open_and_detach() -> Result<()> {
    let ids = [
        r"USB\VID_1209&PID_0001&MI_01\7&AAA&0&0001",
        r"USB\VID_1209&PID_0001&MI_01\7&BBB&0&0001",
    ];
    let timeout = Duration::from_secs(2);
    for serials in [
        [None, None],
        [Some("DUPLICATE"), Some("DUPLICATE")],
        [Some("PADDED\0A"), Some("PADDED\0B")],
    ] {
        for (id, serial) in ids.into_iter().zip(serials) {
            BUS.plug(
                id,
                UsbDetail {
                    vid: 0x1209,
                    pid: 1,
                    serial_number: serial.map(str::to_owned),
                    interface_number: Some(1),
                    ..Default::default()
                },
                vec![UsbInterface {
                    number: 1,
                    alternate: 0,
                    class: 7,
                    bulk_endpoints: vec![1, 0x81],
                }],
            )?;
        }
        let rows = ALLBlue::devices(Transport::Usb, None)?;
        assert_eq!(rows.len(), 2);
        if serials[0] == Some("PADDED\0A") {
            let mut prefix = UsbEndpoint::default_for(0x1209, 1);
            prefix.serial_number = Some("PADDED".into());
            assert_eq!(
                ALLBlue::access_status(crate::AccessRequest::open(prefix))?.status,
                crate::AccessStatus::Unavailable
            );
            let mut exact = UsbEndpoint::default_for(0x1209, 1);
            exact.serial_number = Some("PADDED\0B".into());
            let prepared = ALLBlue::request_access(crate::AccessRequest::open(exact))?;
            assert_eq!(prepared.status, crate::AccessStatus::Ready);
            assert!(matches!(prepared.endpoint,
                Some(crate::Endpoint::Usb(target)) if target.device_id.as_deref() == Some(ids[1])));
            for row in &rows {
                assert!(matches!(&row.detail,
                    crate::DeviceDetail::Usb(detail) if detail.serial_number.as_deref() == Some("PADDED")));
            }
        }
        for id in ids {
            let selected = rows
                .iter()
                .find(|r| r.id == id)
                .ok_or_else(|| crate::Error::new(ErrorCode::NotFound, "fixture missing"))?;
            // The public access/controlled-open path must retain the interface
            // chosen from discovery even when both devices have the same serial.
            let target = selected.to_endpoint()?;
            assert_eq!(
                ALLBlue::access_status(crate::AccessRequest::open(target))?.status,
                crate::AccessStatus::Ready
            );
            let prepared =
                ALLBlue::request_access(crate::AccessRequest::open(selected.to_endpoint()?))?;
            assert_eq!(prepared.status, crate::AccessStatus::Ready);
            let ep = prepared.endpoint.ok_or_else(|| {
                crate::Error::new(ErrorCode::Internal, "Missing prepared USB target")
            })?;
            let crate::Endpoint::Usb(ref usb) = ep else {
                return Err(crate::Error::new(
                    ErrorCode::Internal,
                    "Wrong prepared transport",
                ));
            };
            assert_eq!(usb.device_id.as_deref(), Some(id));
            let prepared_channel = ALLBlue::open_with_options(ep, crate::OpenOptions::default())?;
            BUS.push(id, b"P")?;
            let mut receipt = [0];
            prepared_channel.read_exact(&mut receipt, timeout)?;
            assert_eq!(receipt, *b"P");
            prepared_channel.close()?;
            let ch = ALLBlue::open(selected.to_endpoint()?)?;
            let mut receipt = [0];
            BUS.push(id, b"R")?;
            ch.read_exact(&mut receipt, timeout)?;
            assert_eq!(receipt, *b"R");
            ch.write(b"S", WriteMode::Default)?;
            ch.close()?;
            #[cfg(feature = "async")]
            futures_lite::future::block_on(async {
                let outcome = ALLBlue::request_access_async(crate::AccessRequest::open(
                    selected.to_endpoint()?,
                ))
                .await?;
                assert_eq!(outcome.status, crate::AccessStatus::Ready);
                let options = crate::OpenOptions {
                    interactive: true,
                    ..Default::default()
                };
                let combined =
                    ALLBlue::open_with_options_async(selected.to_endpoint()?, options).await?;
                BUS.push(id, b"I")?;
                combined.read_exact(&mut receipt, timeout).await?;
                assert_eq!(receipt, *b"I");
                combined.close().await?;
                let ch = ALLBlue::open_async(selected.to_endpoint()?).await?;
                BUS.push(id, b"A")?;
                ch.read_exact(&mut receipt, timeout).await?;
                assert_eq!(receipt, *b"A");
                ch.write(b"S", WriteMode::Default).await?;
                ch.close().await
            })?;
            let retained = selected.to_endpoint()?;
            BUS.unplug(id)?;
            assert_eq!(
                ALLBlue::access_status(crate::AccessRequest::open(selected.to_endpoint()?))?.status,
                crate::AccessStatus::Unavailable
            );
            assert_eq!(
                ALLBlue::open(retained).err().map(|e| e.code()),
                Some(ErrorCode::NotFound)
            );
            #[cfg(feature = "async")]
            assert_eq!(
                futures_lite::future::block_on(ALLBlue::open_async(selected.to_endpoint()?))
                    .err()
                    .map(|e| e.code()),
                Some(ErrorCode::NotFound)
            );
        }
    }
    Ok(())
}
