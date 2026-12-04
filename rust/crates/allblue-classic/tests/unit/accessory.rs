use super::*;
use crate::{
    backend::mock::MockBackend, ClassicChannelDriver, ClassicDetail, ClassicDevice,
    ClassicDeviceExt,
};
use allblue_core::WriteMode;
use std::sync::Arc;

#[test]
fn picker_preserves_cancellation_not_found_and_foreign_error_domains() {
    assert!(picker_result(None).is_ok());
    assert!(picker_result(Some((true, 0))).is_ok());
    for (domain, code, expected) in [
        (true, 1, ErrorCode::NotFound),
        (true, 2, ErrorCode::Cancelled),
        (true, 3, ErrorCode::Io),
        (false, 0, ErrorCode::Io),
    ] {
        assert!(matches!(picker_result(Some((domain, code))), Err(e) if e.code() == expected));
    }
}

struct TestRegistration(Arc<AtomicBool>);
impl DiscoveryBackend for TestRegistration {
    fn stop(&self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn attach_and_detach_preserve_open_identity_and_stop_wakes_reader() -> Result<()> {
    let device = ClassicDevice {
        id: "73".into(),
        name: Some("meter".into()),
        detail: ClassicDetail {
            class_of_device: None,
            paired: true,
            rssi: None,
            spp_uuids: vec![],
            mfi_protocols: vec!["com.example.meter".into()],
        },
    };
    let (wake, receive) = mpsc::channel();
    let stopped = Arc::new(AtomicBool::new(false));
    let watch = Arc::new(AccessoryWatcher {
        observer: Box::new(TestRegistration(stopped.clone())),
        wake: wake.clone(),
        receive: Mutex::new(receive),
        stopped: false.into(),
    });
    let backend = MockBackend::new(vec![device.clone()]);
    for attached in [true, false] {
        assert!(wake
            .send(Some(AccessoryEvent {
                attached,
                device: device.clone().into()
            }))
            .is_ok());
        let event = watch.next(false).ok_or_else(Error::disconnected)?;
        assert_eq!(event.attached, attached);
        let endpoint = event.device.to_endpoint()?;
        assert_eq!(endpoint.device_id, "73");
        assert_eq!(endpoint.mfi_protocol.as_deref(), Some("com.example.meter"));
        if attached {
            let channel = ClassicChannelDriver::open(&backend, endpoint)?;
            channel.write(b"A", WriteMode::Default)?;
            let mut data = [0];
            channel.read_exact(&mut data, Duration::from_secs(1))?;
            assert_eq!(data, *b"A");
            channel.close()?;
        }
    }
    let waiting = watch.clone();
    let read = std::thread::spawn(move || waiting.next(true));
    watch.stop();
    assert!(stopped.load(Ordering::Acquire));
    assert!(matches!(read.join(), Ok(None)));
    let _ = wake.send(Some(AccessoryEvent {
        attached: true,
        device: device.into(),
    }));
    assert!(watch.next(false).is_none());
    Ok(())
}
