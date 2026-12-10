//! macOS Bluetooth Classic inquiry, service discovery, and RFCOMM.
pub(crate) fn normalized_address(value: &str) -> allblue_core::Result<String> {
    let [a, b, c, d, e, f] = crate::config::parse_address(value)?;
    Ok(format!("{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}"))
}

pub(crate) fn uses_rfcomm(is_macos: bool, protocol: Option<&str>) -> bool {
    is_macos && protocol.is_none()
}

#[cfg(target_os = "macos")]
pub(crate) use platform::{rfcomm, scan, snapshot};
#[cfg(target_os = "macos")]
mod platform {
    use super::normalized_address;
    use crate::backend::apple_ea::{missing, Control, Events, Notifications, Service};
    use crate::{discovery::ScanSink, ClassicDetail, ClassicDevice, ClassicEndpoint, Uuid};
    use allblue_core::{Error, ErrorCode, Result};
    use allblue_pal::objc_ext::RetainedObjcPtr as Retained;
    use objc2::{define_class, msg_send, AnyThread, DefinedClass};
    use objc2_foundation::{NSObject, NSString};
    use objc2_io_bluetooth::*;
    use std::{
        ffi::c_void,
        ptr,
        sync::{
            atomic::{AtomicI32, Ordering},
            Arc,
        },
        time::{Duration, Instant},
    };

    fn checked(status: i32, message: &str) -> Result<()> {
        if status == 0 {
            Ok(())
        } else {
            Err(Error::new(ErrorCode::Io, message).with_os_error(status))
        }
    }
    fn device_snapshot(device: &IOBluetoothDevice) -> Option<ClassicDevice> {
        // SAFETY: getters operate on this live device. Each untyped SDP element is checked before use.
        unsafe {
            let id = normalized_address(&device.addressString()?.to_string()).ok()?;
            let mut spp_uuids = Vec::new();
            if let Some(records) = device.services() {
                for obj in records.iter() {
                    let Some(record) = obj.downcast_ref::<IOBluetoothSDPServiceRecord>() else {
                        continue;
                    };
                    let mut channel = 0;
                    if record.getRFCOMMChannelID(&mut channel) != 0 {
                        continue;
                    }
                    // ServiceClassIDList is SDP attribute 0x0001, a sequence of service-class UUIDs.
                    let Some(list) = record
                        .getAttributeDataElement(1)
                        .and_then(|e| e.getArrayValue())
                    else {
                        continue;
                    };
                    for item in list.iter() {
                        let Some(uuid) = item
                            .downcast_ref::<IOBluetoothSDPDataElement>()
                            .and_then(|e| e.getUUIDValue())
                            .and_then(|u| u.getUUIDWithLength(16))
                        else {
                            continue;
                        };
                        if let Ok(value) = Uuid::from_slice(&uuid.to_vec()) {
                            spp_uuids.push(value.to_string());
                        }
                    }
                }
            }
            let rssi = device.rawRSSI();
            Some(ClassicDevice {
                id,
                name: {
                    let name: Option<Retained<NSString>> = msg_send![device, name];
                    name.and_then(|n| allblue_core::sanitize_device_text(n.to_string()))
                },
                detail: ClassicDetail {
                    class_of_device: Some(device.classOfDevice()),
                    paired: device.isPaired(),
                    rssi: (rssi != 127).then_some(i16::from(rssi)),
                    spp_uuids,
                    mfi_protocols: vec![],
                },
            })
        }
    }
    fn paired_devices() -> Vec<ClassicDevice> {
        // SAFETY: pairedDevices returns an array; elements are checked before reading device fields.
        unsafe { IOBluetoothDevice::pairedDevices() }.map_or_else(Vec::new, |devices| {
            devices
                .iter()
                .filter_map(|obj| device_snapshot(obj.downcast_ref()?))
                .collect()
        })
    }

    struct InquiryState {
        sink: Arc<dyn ScanSink>,
        control: Arc<Control>,
    }
    define_class!(
        // SAFETY: NSObject has no subclassing requirements and the inquiry owns this delegate's lifetime.
        #[unsafe(super(NSObject))]
        #[name = "ALLBlueClassicInquiryDelegate"]
        #[ivars = InquiryState]
        struct InquiryDelegate;
        impl InquiryDelegate {
            #[unsafe(method(deviceInquiryDeviceFound:device:))]
            fn found(&self, _inquiry: &IOBluetoothDeviceInquiry, device: &IOBluetoothDevice) {
                if let Some(d) = device_snapshot(device) {
                    self.ivars().sink.found(d);
                }
            }
            #[unsafe(method(deviceInquiryComplete:error:aborted:))]
            fn complete(&self, inquiry: &IOBluetoothDeviceInquiry, status: i32, aborted: bool) {
                if aborted || self.ivars().control.is_stopped() {
                    return;
                }
                if let Err(e) = checked(status, "Bluetooth inquiry failed").and_then(|()| {
                    // SAFETY: this completed inquiry is still attached to its live delegate.
                    let status = unsafe { inquiry.start() };
                    checked(status, "Cannot restart Bluetooth inquiry")
                }) {
                    self.ivars().control.stop();
                    self.ivars().sink.report_error(e);
                }
            }
        }
    );
    struct Inquiry {
        inquiry: Retained<IOBluetoothDeviceInquiry>,
        _delegate: Retained<InquiryDelegate>,
    }
    fn inquiry(sink: Arc<dyn ScanSink>, control: Arc<Control>) -> Result<Inquiry> {
        let obj = InquiryDelegate::alloc().set_ivars(InquiryState { sink, control });
        // SAFETY: the retained delegate implements the inquiry selectors and outlives the inquiry.
        unsafe {
            let delegate: Retained<InquiryDelegate> = msg_send![super(obj), init];
            let inquiry = IOBluetoothDeviceInquiry::inquiryWithDelegate(Some(&delegate))
                .ok_or_else(|| missing("No Bluetooth inquiry available"))?;
            let scan = Inquiry {
                inquiry,
                _delegate: delegate,
            };
            checked(scan.inquiry.start(), "Cannot start Bluetooth inquiry")?;
            Ok(scan)
        }
    }
    impl Drop for Inquiry {
        fn drop(&mut self) {
            // SAFETY: teardown runs on the inquiry's owning run loop before the delegate is released.
            unsafe {
                self.inquiry.setDelegate(None);
                self.inquiry.stop();
            }
        }
    }

    const PENDING: i32 = i32::MIN;
    fn lookup(
        device: &IOBluetoothDevice,
        uuid: Uuid,
        deadline: Instant,
        control: &Control,
    ) -> Result<u8> {
        // SAFETY: nil requests an asynchronous SDP refresh without registering a callback target.
        // The device is retained through the query and its last update identifies a fresh snapshot.
        let previous = unsafe { device.getLastServicesUpdate() };
        // SAFETY: performSDPQuery explicitly accepts nil when completion is observed through the cache.
        let status = unsafe { device.performSDPQuery(None) };
        checked(status, "Cannot start service discovery")?;
        loop {
            // SAFETY: the device owns the timestamp and this getter returns a retained copy.
            if unsafe { device.getLastServicesUpdate() } != previous {
                break;
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(Error::new(
                    ErrorCode::Timeout,
                    "Bluetooth service discovery timed out",
                ));
            }
            let next = deadline.min(now + Duration::from_millis(50));
            if let Err(e) = control.wait(Some(next)) {
                if e.code() != ErrorCode::Timeout {
                    return Err(e);
                }
            }
        }
        // SAFETY: uuid has exactly 16 network-order bytes, and channel is writable for one channel ID.
        unsafe {
            let uuid =
                IOBluetoothSDPUUID::uuidWithBytes_length(uuid.as_bytes().as_ptr().cast(), 16)
                    .ok_or_else(|| missing("Invalid service UUID"))?;
            let record = device
                .getServiceRecordForUUID(Some(&uuid))
                .ok_or_else(|| missing("RFCOMM service not found"))?;
            let mut channel = 0;
            checked(
                record.getRFCOMMChannelID(&mut channel),
                "Missing RFCOMM channel ID",
            )?;
            Ok(channel)
        }
    }

    struct LinkState {
        events: Arc<Events>,
        control: Arc<Control>,
        opened: AtomicI32,
    }
    define_class!(
        // SAFETY: NSObject permits subclassing and the channel delegate is retained until detached.
        #[unsafe(super(NSObject))]
        #[name = "ALLBlueClassicRFCOMMDelegate"]
        #[ivars = LinkState]
        struct LinkDelegate;
        impl LinkDelegate {
            #[unsafe(method(rfcommChannelOpenComplete:status:))]
            fn opened(&self, _channel: &IOBluetoothRFCOMMChannel, status: i32) {
                self.ivars().opened.store(status, Ordering::Release);
                self.ivars().control.wake();
            }
            #[unsafe(method(rfcommChannelData:data:length:))]
            fn data(&self, _channel: &IOBluetoothRFCOMMChannel, bytes: *const c_void, len: usize) {
                if !bytes.is_null() && len > 0 {
                    // SAFETY: IOBluetooth lends len initialized bytes for this callback; delivery copies them.
                    self.ivars()
                        .events
                        .data(unsafe { std::slice::from_raw_parts(bytes.cast(), len) });
                }
            }
            #[unsafe(method(rfcommChannelClosed:))]
            fn closed(&self, _channel: &IOBluetoothRFCOMMChannel) {
                self.ivars().control.stop();
            }
            #[unsafe(method(rfcommChannelQueueSpaceAvailable:))]
            fn ready(&self, _channel: &IOBluetoothRFCOMMChannel) {
                self.ivars().events.writable(true);
                self.ivars().control.wake();
            }
            #[unsafe(method(rfcommChannelFlowControlChanged:))]
            fn flow(&self, channel: &IOBluetoothRFCOMMChannel) {
                // SAFETY: the callback borrows the open channel while sampling flow control.
                self.ivars()
                    .events
                    .writable(!unsafe { channel.isTransmissionPaused() });
                self.ivars().control.wake();
            }
        }
    );

    struct DeviceLink(Retained<IOBluetoothDevice>);
    impl Drop for DeviceLink {
        fn drop(&mut self) {
            // SAFETY: release this worker's baseband connection after closing its RFCOMM channel.
            unsafe {
                self.0.closeConnection();
            }
        }
    }
    struct Rfcomm {
        channel: Retained<IOBluetoothRFCOMMChannel>,
        delegate: Retained<LinkDelegate>,
        _device: DeviceLink,
        mtu: usize,
    }
    impl Service for Rfcomm {
        fn mtu(&self) -> usize {
            self.mtu
        }
        fn writable(&self) -> bool {
            // SAFETY: the worker owns this live channel and checks flow immediately before writing.
            !unsafe { self.channel.isTransmissionPaused() }
        }
        fn write(&self, buf: &mut [u8]) -> Result<usize> {
            let len = buf.len().min(self.mtu) as u16;
            // SAFETY: len is bounded by the negotiated u16 MTU and the buffer lives through writeSync.
            let status = unsafe { self.channel.writeSync_length(buf.as_mut_ptr().cast(), len) };
            checked(status, "RFCOMM write failed")?;
            self.delegate.ivars().events.writable(self.writable());
            Ok(usize::from(len))
        }
    }
    impl Drop for Rfcomm {
        fn drop(&mut self) {
            // SAFETY: detach the retained delegate and close on the channel's owner loop.
            unsafe {
                self.channel.setDelegate(None);
                self.channel.closeChannel();
            }
            self.delegate.ivars().events.end();
        }
    }
    pub(crate) fn snapshot() -> Vec<ClassicDevice> {
        let mut devices = paired_devices();
        devices.extend(crate::backend::apple_ea::snapshot());
        devices
    }
    struct Scan {
        _inquiry: Inquiry,
        _notifications: Notifications,
    }
    impl Service for Scan {}
    pub(crate) fn scan(sink: Arc<dyn ScanSink>, control: Arc<Control>) -> Result<Box<dyn Service>> {
        let notifications = Notifications::scan(sink.clone());
        Ok(Box::new(Scan {
            _inquiry: inquiry(sink, control)?,
            _notifications: notifications,
        }))
    }

    pub(crate) fn rfcomm(
        ep: &ClassicEndpoint,
        deadline: Instant,
        control: Arc<Control>,
        events: Arc<Events>,
    ) -> Result<Box<dyn Service>> {
        let address = normalized_address(&ep.device_id)?.replace(':', "-");
        // SAFETY: device creation accepts a live, canonical dashed Bluetooth address.
        let device = DeviceLink(
            unsafe {
                IOBluetoothDevice::deviceWithAddressString(Some(&NSString::from_str(&address)))
            }
            .ok_or_else(|| missing("Bluetooth device not found"))?,
        );
        let id = match ep.direct_channel()? {
            Some(id) => id,
            None => lookup(&device.0, ep.spp_uuid, deadline, &control)?,
        };
        let obj = LinkDelegate::alloc().set_ivars(LinkState {
            events,
            control: control.clone(),
            opened: AtomicI32::new(PENDING),
        });
        // SAFETY: init completes the allocated delegate, which implements the RFCOMM callbacks.
        let delegate: Retained<LinkDelegate> = unsafe { msg_send![super(obj), init] };
        let mut raw: *mut IOBluetoothRFCOMMChannel = ptr::null_mut();
        // SAFETY: the selector takes a writable channel pointer, u8 ID, and retained delegate.
        // It transfers a +1 channel to the caller, including for asynchronous opens.
        let status: i32 = unsafe {
            msg_send![&*device.0,openRFCOMMChannelAsync:&mut raw,withChannelID:id,delegate:&*delegate]
        };
        // SAFETY: the out parameter is null or an owned channel as documented by IOBluetooth.
        let channel = unsafe { Retained::from_raw(raw) };
        checked(status, "Cannot open RFCOMM channel")?;
        let channel = channel.ok_or_else(Error::disconnected)?;
        let mut link = Rfcomm {
            channel,
            delegate,
            _device: device,
            mtu: 0,
        };
        loop {
            let status = link.delegate.ivars().opened.load(Ordering::Acquire);
            if status != PENDING {
                checked(status, "RFCOMM open failed")?;
                break;
            }
            control.wait(Some(deadline))?;
        }
        // SAFETY: the channel has completed opening on this thread.
        link.mtu = usize::from(unsafe { link.channel.getMTU() });
        if link.mtu == 0 {
            return Err(Error::new(ErrorCode::Io, "Invalid RFCOMM MTU"));
        }
        link.delegate.ivars().events.writable(link.writable());
        Ok(Box::new(link))
    }
}
