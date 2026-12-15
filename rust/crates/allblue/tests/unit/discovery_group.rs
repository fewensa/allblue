use super::*;

const ENABLED: &[Transport] = crate::supported_transports();
use std::sync::atomic::{AtomicUsize, Ordering};

fn device(kind: Transport, id: &str) -> ALLBlueDevice {
    use crate::{
        BleDetail, ClassicDetail, DeviceDetail, NetDetail, NetProtocol, SerialDetail, UsbDetail,
    };
    let detail = match kind {
        Transport::Ble => DeviceDetail::Ble(BleDetail {
            rssi: -30,
            connectable: true,
            service_uuids: vec![],
            manufacturer_data: vec![],
            ..Default::default()
        }),
        Transport::Classic => DeviceDetail::Classic(ClassicDetail {
            class_of_device: None,
            paired: true,
            rssi: None,
            spp_uuids: vec![],
            mfi_protocols: vec![],
        }),
        Transport::Usb => DeviceDetail::Usb(UsbDetail {
            vid: 1,
            pid: 2,
            serial_number: Some(id.into()),
            interface_number: Some(3),
            ..Default::default()
        }),
        Transport::Net => DeviceDetail::Net(NetDetail {
            host: "localhost".into(),
            port: 8080,
            protocol: NetProtocol::Tcp,
            interface_name: None,
            interface_index: None,
            network_handle: None,
            hostname: None,
            service_instance_name: None,
            service_type: None,
            txt_records: Vec::new(),
            raw_probe_response: Vec::new(),
        }),
        _ => DeviceDetail::Serial(SerialDetail {
            path: id.into(),
            vid: None,
            pid: None,
            serial_number: None,
        }),
    };
    ALLBlueDevice {
        id: id.into(),
        name: None,
        transport: kind,
        detail,
    }
}

struct CountStops(Arc<AtomicUsize>);
impl DiscoveryBackend for CountStops {
    fn stop(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn snapshot_filters_each_enabled_transport_and_preserves_endpoints() -> Result<()> {
    use crate::ALLBlueDeviceExt;
    if ENABLED.is_empty() {
        return Ok(());
    }
    let items = snapshots(Transport::All, Some(&|d| d.id == "keep"), |t| {
        Ok(vec![device(t, "skip"), device(t, "keep")])
    })?;
    assert_eq!(items.len(), ENABLED.len());
    for (d, &kind) in items.iter().zip(ENABLED) {
        assert_eq!(d.transport, kind);
        assert_eq!(d.id, "keep");
        match d.to_endpoint()? {
            #[cfg(feature = "ble")]
            crate::Endpoint::Ble(ep) => assert_eq!(ep.device_id, d.id),
            #[cfg(feature = "classic")]
            crate::Endpoint::Classic(ep) => assert_eq!(ep.device_id, d.id),
            #[cfg(feature = "usb")]
            crate::Endpoint::Usb(ep) => assert_eq!(
                (
                    ep.vid,
                    ep.pid,
                    ep.serial_number.as_deref(),
                    ep.interface_number
                ),
                (1, 2, Some("keep"), Some(3))
            ),
            #[cfg(feature = "serial")]
            crate::Endpoint::Serial(ep) => assert_eq!(ep.path, d.id),
            #[cfg(feature = "net")]
            crate::Endpoint::Tcp(ep) => assert_eq!(ep.port, 8080),
            #[cfg(feature = "net")]
            crate::Endpoint::Udp(_) => panic!("Unexpected UDP endpoint"),
            crate::Endpoint::Custom(_) => panic!("Unexpected custom endpoint"),
        }
    }
    Ok(())
}

#[test]
fn absent_transport_is_skipped_only_in_aggregate() -> Result<()> {
    let absent = [
        Error::new(ErrorCode::Unsupported, "Unavailable"),
        Error::new(ErrorCode::NotFound, "No powered Bluetooth adapter"),
    ];
    for err in absent {
        for &missing in ENABLED {
            let source = |kind| {
                if kind == missing {
                    Err(err.clone())
                } else {
                    Ok(vec![device(kind, "live")])
                }
            };
            assert_eq!(
                snapshots(missing, None, source).err().map(|e| e.code()),
                Some(err.code())
            );
            assert_eq!(
                snapshots(Transport::All, None, source)?.len(),
                ENABLED.len() - 1
            );
        }
    }
    for &source in ENABLED {
        let failed = snapshots(Transport::All, None, |t| {
            if t == source {
                Err(Error::new(ErrorCode::Permission, "Denied"))
            } else {
                Ok(vec![])
            }
        });
        assert_eq!(failed.err().map(|e| e.code()), Some(ErrorCode::Permission));
    }
    Ok(())
}

#[test]
fn active_scans_share_a_filtered_queue_and_stop_exactly_once() -> Result<()> {
    if ENABLED.is_empty() {
        return Ok(());
    }
    for explicit in [false, true] {
        let stops = Arc::new(AtomicUsize::new(0));
        let mut sinks = Vec::new();
        let mut watcher = watch(
            Transport::All,
            Some(DeviceFilter::new(|d| d.id == "match")),
            |kind, sink| {
                sinks.push((kind, sink));
                Ok(Box::new(CountStops(stops.clone())))
            },
        )?;
        for (kind, sink) in sinks {
            sink.push_device(device(kind, "skip"));
            sink.push_device(device(kind, "match"));
            assert_eq!(watcher.try_next()?, Some(device(kind, "match")));
        }
        if explicit {
            watcher.stop();
            watcher.stop();
            assert!(watcher.next().is_none());
        }
        drop(watcher);
        assert_eq!(stops.load(Ordering::SeqCst), ENABLED.len());
    }
    Ok(())
}

#[test]
fn later_startup_failure_releases_earlier_scan() {
    let stops = Arc::new(AtomicUsize::new(0));
    let failure_at = ENABLED.last().copied();
    let result = watch(Transport::All, None, |kind, _| {
        if Some(kind) == failure_at {
            return Err(Error::new(ErrorCode::Io, "Scan startup failed"));
        }
        Ok(Box::new(CountStops(stops.clone())))
    });
    if ENABLED.is_empty() {
        assert!(matches!(result, Err(err) if err.code() == ErrorCode::Unsupported));
    } else {
        assert!(matches!(result, Err(err) if err.code() == ErrorCode::Io));
    }
    assert_eq!(
        stops.load(Ordering::SeqCst),
        ENABLED.len().saturating_sub(1)
    );
}

#[cfg(all(
    feature = "async",
    feature = "serial",
    any(
        windows,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos"
    )
))]
#[test]
fn device_stream_wakes_on_arrival_and_terminates_on_stop() -> Result<()> {
    use futures_lite::{future, StreamExt};
    let mut sender = None;
    let mut watcher = watch(Transport::Serial, None, |_, sink| {
        sender = Some(sink);
        Ok(Box::new(CountStops(Arc::default())))
    })?;
    future::block_on(async {
        let mut next = Box::pin(StreamExt::next(&mut watcher));
        assert!(future::poll_once(&mut next).await.is_none());
        let sink = sender.ok_or_else(|| Error::new(ErrorCode::Internal, "Missing sink"))?;
        sink.push_device(device(Transport::Serial, "port"));
        assert_eq!(next.await, Some(device(Transport::Serial, "port")));
        watcher.stop();
        assert!(StreamExt::next(&mut watcher).await.is_none());
        Ok(())
    })
}

#[test]
fn wildcard_scan_skips_network_discovery() -> Result<()> {
    for interactive in [false, true] {
        assert!(!crate::ALLBlue::prepare_discovery_source(
            Transport::All,
            Transport::Net,
            interactive,
            &crate::OpenControl::new(None)?
        )?);
    }
    Ok(())
}
