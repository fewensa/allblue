use super::{
    event::Event,
    peripheral,
    read::{Action, Reads},
    write::{Write, Writes},
};
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::objc_ext::RetainedObjcPtr as Retained;
use objc2::{
    define_class, msg_send,
    runtime::{AnyObject, ProtocolObject},
    AnyThread, DefinedClass, Message,
};
use objc2_core_bluetooth::*;
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString,
};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

pub(super) struct Fields {
    scan: Option<super::interop::NativeScan>,
    pub emit: Arc<dyn Fn(Event) + Send + Sync>,
    pub target: RefCell<Option<String>>,
    pub peripheral: RefCell<Option<Retained<CBPeripheral>>>,
    pub handles: RefCell<Vec<Retained<CBCharacteristic>>>,
    pub reads: RefCell<Reads>,
    pub writes: RefCell<Writes>,
    operation_error: RefCell<Option<Error>>,
    pending: Cell<usize>,
    discovery_error: RefCell<Option<Error>>,
}

define_class!(
    // SAFETY: NSObject is the direct superclass; fields are accessed only on one serial queue.
    #[unsafe(super(NSObject))]
    #[name = "ALLBlueBleCentralDelegate"]
    #[ivars = Fields]
    pub(super) struct Delegate;

    // SAFETY: NSObject implements the required base protocol methods.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: The method signatures match CBCentralManagerDelegate. The manager owns the queue.
    unsafe impl CBCentralManagerDelegate for Delegate {
        #[unsafe(method(centralManagerDidUpdateState:))]
        fn power(&self, c: &CBCentralManager) {
            // SAFETY: Called by the manager on its queue.
            let state = unsafe { c.state() };
            if objc2::available!(macos = 10.15, ios = 13.1, tvos = 13.1, watchos = 6.1) {
                // SAFETY: this class property is available on the checked OS versions.
                let authorization = unsafe { CBManager::authorization_class() };
                if matches!(
                    authorization,
                    CBManagerAuthorization::Denied | CBManagerAuthorization::Restricted
                ) {
                    self.emit(Event::Power(Err(Error::new(
                        ErrorCode::Permission,
                        "Bluetooth access denied",
                    ))));
                    return;
                }
            }
            let result = match state {
                CBManagerState::Unknown | CBManagerState::Resetting => {
                    self.emit(Event::Resetting);
                    return;
                }
                CBManagerState::PoweredOn => Ok(()),
                CBManagerState::Unauthorized => {
                    Err(Error::new(ErrorCode::Permission, "Bluetooth access denied"))
                }
                CBManagerState::Unsupported => Err(Error::new(
                    ErrorCode::Unsupported,
                    "Bluetooth LE is unsupported",
                )),
                _ => Err(Error::new(
                    ErrorCode::Io,
                    "Bluetooth adapter is unavailable",
                )),
            };
            self.emit(Event::Power(result));
        }
        #[unsafe(method(centralManager:didDiscoverPeripheral:advertisementData:RSSI:))]
        fn discovered(
            &self,
            c: &CBCentralManager,
            p: &CBPeripheral,
            ad: &NSDictionary<NSString, AnyObject>,
            rssi: &NSNumber,
        ) {
            if self
                .ivars()
                .target
                .borrow()
                .as_ref()
                .is_some_and(|id| id.eq_ignore_ascii_case(&peripheral::id(p)))
            {
                self.ivars().target.replace(None);
                // SAFETY: This scan and the discovered peripheral belong to this manager.
                unsafe {
                    c.stopScan();
                }
                self.connect(c, p);
            } else if let Some(scan) = &self.ivars().scan {
                let ad_view =
                    super::super::state::advertisement(peripheral::advertisement(p, ad, rssi));
                scan(
                    ad_view,
                    std::ptr::from_ref(p).cast_mut().cast(),
                    std::ptr::from_ref(ad).cast_mut().cast(),
                );
            } else {
                self.emit(Event::Advertisement(peripheral::advertisement(p, ad, rssi)));
            }
        }
        #[unsafe(method(centralManager:didConnectPeripheral:))]
        fn connected(&self, _: &CBCentralManager, p: &CBPeripheral) {
            if !self
                .ivars()
                .peripheral
                .borrow()
                .as_ref()
                .is_some_and(|peer| std::ptr::eq(&**peer, p))
            {
                return;
            }

            self.emit(Event::Connected(Ok(())));
        }
        #[unsafe(method(centralManager:didFailToConnectPeripheral:error:))]
        fn failed(&self, _: &CBCentralManager, p: &CBPeripheral, error: Option<&NSError>) {
            if !self
                .ivars()
                .peripheral
                .borrow()
                .as_ref()
                .is_some_and(|peer| std::ptr::eq(&**peer, p))
            {
                return;
            }

            self.emit(Event::Connected(Err(status(error).err().unwrap_or_else(
                || Error::new(ErrorCode::Io, "Bluetooth connection failed"),
            ))));
        }
        #[unsafe(method(centralManager:didDisconnectPeripheral:error:))]
        fn lost(&self, _: &CBCentralManager, p: &CBPeripheral, error: Option<&NSError>) {
            if !self
                .ivars()
                .peripheral
                .borrow()
                .as_ref()
                .is_some_and(|peer| std::ptr::eq(&**peer, p))
            {
                return;
            }

            let diagnostic = error.map(|e| {
                Error::new(
                    ErrorCode::Disconnected,
                    format!(
                        "Bluetooth link lost ({} {}): {}",
                        e.domain(),
                        e.code(),
                        e.localizedDescription()
                    ),
                )
            });
            self.emit(Event::Disconnected(diagnostic));
        }
    }
    // SAFETY: These signatures implement CBPeripheralDelegate on the same manager queue.
    unsafe impl CBPeripheralDelegate for Delegate {
        #[unsafe(method(peripheral:didDiscoverServices:))]
        fn services(&self, p: &CBPeripheral, error: Option<&NSError>) {
            if let Err(e) = status(error) {
                self.emit(Event::Services(Err(e)));
                return;
            }
            // SAFETY: The callback supplies the peripheral and its freshly discovered services.
            unsafe {
                let services = p.services().map(|s| s.to_vec()).unwrap_or_default();
                self.ivars().pending.set(services.len());
                if services.is_empty() {
                    self.emit(Event::Services(Ok(vec![])));
                }
                for service in services {
                    p.discoverCharacteristics_forService(None, &service);
                }
            }
        }
        #[unsafe(method(peripheral:didDiscoverCharacteristicsForService:error:))]
        fn characteristics(&self, p: &CBPeripheral, _: &CBService, error: Option<&NSError>) {
            let f = self.ivars();
            if let Err(e) = status(error) {
                f.discovery_error.replace(Some(e));
            }
            let Some(left) = f.pending.get().checked_sub(1) else {
                return;
            };
            f.pending.set(left);
            if left == 0 {
                let result = match f.discovery_error.take() {
                    Some(e) => Err(e),
                    None => Ok(peripheral::collect(p, &mut f.handles.borrow_mut())),
                };
                self.emit(Event::Services(result));
            }
        }
        #[unsafe(method(peripheral:didUpdateNotificationStateForCharacteristic:error:))]
        fn subscribed(&self, p: &CBPeripheral, c: &CBCharacteristic, error: Option<&NSError>) {
            if let Some(i) = self.index(c) {
                // SAFETY: this characteristic was supplied by the delegate.
                let notifying = unsafe { c.isNotifying() };
                let action =
                    self.ivars()
                        .reads
                        .borrow_mut()
                        .subscription(i, notifying, status(error));
                if let Some(action) = action {
                    self.apply(i, p, c, action);
                }
            }
        }
        #[unsafe(method(peripheral:didUpdateValueForCharacteristic:error:))]
        fn value(&self, p: &CBPeripheral, c: &CBCharacteristic, error: Option<&NSError>) {
            if let Some(i) = self.index(c) {
                let result = status(error).and_then(|()| {
                    // SAFETY: Copy the immutable value before returning from its delegate callback.
                    unsafe { c.value() }
                        .map(|b| b.to_vec())
                        .ok_or_else(|| Error::new(ErrorCode::Io, "Missing characteristic value"))
                });
                let action = self.ivars().reads.borrow_mut().value(i, result);
                self.apply(i, p, c, action);
            }
        }
        #[unsafe(method(peripheral:didWriteValueForCharacteristic:error:))]
        fn wrote(&self, p: &CBPeripheral, c: &CBCharacteristic, error: Option<&NSError>) {
            if let Some(i) = self.index(c) {
                self.ivars()
                    .writes
                    .borrow_mut()
                    .acknowledge(i, status(error));
                self.pump_writes(p);
            }
        }
        #[unsafe(method(peripheral:didReadRSSI:error:))]
        fn rssi(&self, _: &CBPeripheral, rssi: &NSNumber, error: Option<&NSError>) {
            self.emit(Event::Rssi(status(error).map(|()| rssi.shortValue())));
        }
        #[unsafe(method(peripheralIsReadyToSendWriteWithoutResponse:))]
        fn ready(&self, p: &CBPeripheral) {
            self.pump_writes(p);
            // SAFETY: the ready delegate callback supplies the peripheral on its queue.
            self.emit(Event::Ready(unsafe { p.canSendWriteWithoutResponse() }));
        }
    }
);

impl Delegate {
    pub(super) fn new(
        emit: Arc<dyn Fn(Event) + Send + Sync>,
        scan: Option<super::interop::NativeScan>,
    ) -> Retained<Self> {
        let fields = Fields {
            scan,
            emit,
            target: Default::default(),
            peripheral: Default::default(),
            handles: Default::default(),
            reads: Default::default(),
            writes: Default::default(),
            operation_error: Default::default(),
            pending: Cell::new(0),
            discovery_error: Default::default(),
        };
        let this = Self::alloc().set_ivars(fields);
        // SAFETY: All ivars are initialized before calling NSObject's initializer.
        unsafe { msg_send![super(this), init] }
    }
    fn index(&self, c: &CBCharacteristic) -> Option<usize> {
        self.ivars()
            .handles
            .borrow()
            .iter()
            .position(|old| std::ptr::eq(&**old, c))
    }
    pub(super) fn apply(&self, i: usize, p: &CBPeripheral, c: &CBCharacteristic, action: Action) {
        // SAFETY: p and c belong to this session on its serial queue.
        unsafe {
            match action {
                Action::Read => p.readValueForCharacteristic(c),
                Action::Notify(enabled) => p.setNotifyValue_forCharacteristic(enabled, c),
                Action::Notification(value) => self.emit(Event::Data(i, value)),
                Action::Complete(reply, value) => reply.complete(value),
                Action::Subscription(result) => self.emit(Event::Subscription(result)),
            }
        }
    }
    pub(super) fn queue_write(&self, peripheral: &CBPeripheral, write: Write) {
        self.ivars().writes.borrow_mut().push(write);
        self.pump_writes(peripheral);
    }

    fn pump_writes(&self, peripheral: &CBPeripheral) {
        loop {
            // SAFETY: All accesses to this peripheral are on its serial queue.
            let ready = unsafe { peripheral.canSendWriteWithoutResponse() };
            let next = self.ivars().writes.borrow_mut().next(ready);
            let Some(write) = next else {
                if !ready {
                    self.emit(Event::Ready(false));
                }
                return;
            };
            let characteristic = self.ivars().handles.borrow().get(write.index).cloned();
            let Some(characteristic) = characteristic else {
                write.completion.finish(Err(Error::disconnected()));
                continue;
            };
            let payload = NSData::with_bytes(&write.data);
            if !write.completion.submit() {
                continue;
            }
            let kind = if write.response {
                self.ivars().writes.borrow_mut().submitted(&write);
                CBCharacteristicWriteType::WithResponse
            } else {
                CBCharacteristicWriteType::WithoutResponse
            };
            // SAFETY: The queue owns this peripheral and its retained characteristic.
            unsafe {
                peripheral.writeValue_forCharacteristic_type(&payload, &characteristic, kind)
            };
            write.completion.handed_off();
            if !write.response {
                write.completion.finish(Ok(write.data.len()));
            }
        }
    }

    pub(super) fn check_operations(&self) -> Result<()> {
        self.ivars()
            .operation_error
            .borrow()
            .clone()
            .map_or(Ok(()), Err)
    }

    pub(super) fn resume_writes(&self) {
        if let Some(peripheral) = self.ivars().peripheral.borrow().clone() {
            self.pump_writes(&peripheral);
        }
    }

    pub(super) fn close_operations(&self, error: &Error) {
        self.ivars()
            .operation_error
            .borrow_mut()
            .get_or_insert_with(|| error.clone());
        self.ivars().reads.borrow_mut().close(error);
        self.ivars().writes.borrow_mut().close(error);
    }

    pub(super) fn emit(&self, event: Event) {
        match &event {
            Event::Power(Err(error)) => self.close_operations(error),
            Event::Disconnected(error) => {
                self.close_operations(error.as_ref().unwrap_or(&Error::disconnected()))
            }
            Event::Resetting if self.ivars().peripheral.borrow().is_some() => {
                self.close_operations(&Error::disconnected());
            }
            _ => {}
        }
        (self.ivars().emit)(event);
    }
    pub(super) fn connect(&self, c: &CBCentralManager, p: &CBPeripheral) {
        self.ivars().peripheral.replace(Some(p.retain()));
        // SAFETY: Both delegates are retained by Central until cancellation on this queue.
        unsafe {
            p.setDelegate(Some(ProtocolObject::from_ref(self)));
            c.connectPeripheral_options(p, None);
        }
    }
}

fn status(error: Option<&NSError>) -> Result<()> {
    match error {
        Some(e) => Err(Error::new(
            ErrorCode::Io,
            e.localizedDescription().to_string(),
        )),
        None => Ok(()),
    }
}
