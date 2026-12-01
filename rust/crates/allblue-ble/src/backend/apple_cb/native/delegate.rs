use super::{event::Event, peripheral};
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::objc_ext::RetainedObjcPtr as Retained;
use objc2::{
    define_class, msg_send,
    runtime::{AnyObject, ProtocolObject},
    AnyThread, DefinedClass, Message,
};
use objc2_core_bluetooth::*;
use objc2_foundation::{NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

pub(super) struct Fields {
    pub emit: Arc<dyn Fn(Event) + Send + Sync>,
    pub target: RefCell<Option<String>>,
    pub peripheral: RefCell<Option<Retained<CBPeripheral>>>,
    pub handles: RefCell<Vec<Retained<CBCharacteristic>>>,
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
            } else {
                self.emit(Event::Advertisement(peripheral::advertisement(p, ad, rssi)));
            }
        }
        #[unsafe(method(centralManager:didConnectPeripheral:))]
        fn connected(&self, _: &CBCentralManager, _: &CBPeripheral) {
            self.emit(Event::Connected(Ok(())));
        }
        #[unsafe(method(centralManager:didFailToConnectPeripheral:error:))]
        fn failed(&self, _: &CBCentralManager, _: &CBPeripheral, error: Option<&NSError>) {
            self.emit(Event::Connected(Err(status(error).err().unwrap_or_else(
                || Error::new(ErrorCode::Io, "Bluetooth connection failed"),
            ))));
        }
        #[unsafe(method(centralManager:didDisconnectPeripheral:error:))]
        fn lost(&self, _: &CBCentralManager, _: &CBPeripheral, _: Option<&NSError>) {
            self.emit(Event::Disconnected);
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
        fn subscribed(&self, _: &CBPeripheral, c: &CBCharacteristic, error: Option<&NSError>) {
            let result = status(error).and_then(|()| {
                // SAFETY: CoreBluetooth supplies the characteristic after updating its CCCD.
                if unsafe { c.isNotifying() } {
                    Ok(())
                } else {
                    Err(Error::new(ErrorCode::Io, "Notifications were not enabled"))
                }
            });
            self.emit(Event::Subscription(result));
        }
        #[unsafe(method(peripheral:didUpdateValueForCharacteristic:error:))]
        fn value(&self, _: &CBPeripheral, c: &CBCharacteristic, error: Option<&NSError>) {
            let index = self
                .ivars()
                .handles
                .borrow()
                .iter()
                .position(|old| std::ptr::eq(&**old, c));
            if let Some(i) = index {
                let result = status(error).and_then(|()| {
                    // SAFETY: Copy the immutable value before returning from its delegate callback.
                    unsafe { c.value() }
                        .map(|b| b.to_vec())
                        .ok_or_else(|| Error::new(ErrorCode::Io, "Missing characteristic value"))
                });
                self.emit(Event::Data(i, result));
            }
        }
        #[unsafe(method(peripheral:didWriteValueForCharacteristic:error:))]
        fn wrote(&self, _: &CBPeripheral, _: &CBCharacteristic, error: Option<&NSError>) {
            self.emit(Event::Write(status(error)));
        }
        #[unsafe(method(peripheral:didReadRSSI:error:))]
        fn rssi(&self, _: &CBPeripheral, rssi: &NSNumber, error: Option<&NSError>) {
            self.emit(Event::Rssi(status(error).map(|()| rssi.shortValue())));
        }
        #[unsafe(method(peripheralIsReadyToSendWriteWithoutResponse:))]
        fn ready(&self, _: &CBPeripheral) {
            self.emit(Event::Ready(true));
        }
    }
);

impl Delegate {
    pub(super) fn new(emit: Arc<dyn Fn(Event) + Send + Sync>) -> Retained<Self> {
        let fields = Fields {
            emit,
            target: Default::default(),
            peripheral: Default::default(),
            handles: Default::default(),
            pending: Cell::new(0),
            discovery_error: Default::default(),
        };
        let this = Self::alloc().set_ivars(fields);
        // SAFETY: All ivars are initialized before calling NSObject's initializer.
        unsafe { msg_send![super(this), init] }
    }
    pub(super) fn emit(&self, event: Event) {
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
