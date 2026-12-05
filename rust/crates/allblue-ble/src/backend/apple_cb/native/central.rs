use super::{
    delegate::Delegate,
    event::{Event, Peripheral},
    peripheral,
    write::{Completion, Write},
};
use crate::{BleReadControl, BleReadMatcher, BleReadOperation, BleReadPolicy};
use allblue_core::{Error, ErrorCode, Result, WriteControl};
use allblue_pal::objc_ext::RetainedObjcPtr as Retained;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::{
    runtime::{AnyObject, ProtocolObject},
    AnyThread, DefinedClass,
};
use objc2_core_bluetooth::*;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSUUID};
use std::sync::{Arc, Mutex};

pub(super) struct Objects {
    pub(super) manager_proxy: Option<Retained<super::proxy::Proxy>>,
    pub(super) peripheral_proxy: Option<Retained<super::proxy::Proxy>>,
    pub(super) scan_session: bool,
    pub(super) owns_connection: bool,
    pub(super) manager: Retained<CBCentralManager>,
    pub(super) delegate: Retained<Delegate>,
}
// SAFETY: Central creates, uses, and destroys these objects only on its private serial queue.
// The mutex transports ownership into queue closures; no Objective-C reference escapes.
unsafe impl Send for Objects {}

pub struct Central {
    pub(super) queue: DispatchRetained<DispatchQueue>,
    pub(super) objects: Arc<Mutex<Option<Objects>>>,
}

impl Objects {
    fn require_exclusive_delegate(&self) -> Result<()> {
        if self.peripheral_proxy.is_some() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "CoreBluetooth cannot attribute callbacks on a shared peripheral delegate",
            ));
        }
        Ok(())
    }

    fn with_peripheral<T>(
        &self,
        work: impl FnOnce(&CBPeripheral, &Delegate) -> Result<T>,
    ) -> Result<T> {
        let delegate = &self.delegate;
        let peripheral = delegate
            .ivars()
            .peripheral
            .borrow()
            .clone()
            .ok_or_else(closed)?;
        // SAFETY: this method is called only on the owning delegate queue.
        if unsafe { peripheral.state() } != CBPeripheralState::Connected {
            return Err(closed());
        }
        delegate.check_operations()?;
        work(&peripheral, delegate)
    }
}

fn option(key: &NSString, value: bool) -> Retained<NSDictionary<NSString, AnyObject>> {
    NSDictionary::from_slices(&[key], &[&*NSNumber::new_bool(value)])
}
fn closed() -> Error {
    Error::new(ErrorCode::Disconnected, "Bluetooth session closed")
}
impl Central {
    /// Events run on the manager queue. Consumers must return without waiting on this central.
    pub fn new(emit: Arc<dyn Fn(Event) + Send + Sync>) -> Self {
        Self::on_queue(DispatchQueue::new("io.allblue.ble", None), emit, None)
    }
    pub(super) fn on_queue(
        queue: DispatchRetained<DispatchQueue>,
        emit: Arc<dyn Fn(Event) + Send + Sync>,
        scan: Option<super::interop::NativeScan>,
    ) -> Self {
        let mut objects = None;
        queue.exec_sync(|| {
            let delegate = Delegate::new(emit, scan);
            // SAFETY: The delegate and serial queue outlive the manager. The option takes NSNumber.
            let manager = unsafe {
                CBCentralManager::initWithDelegate_queue_options(
                    CBCentralManager::alloc(),
                    Some(ProtocolObject::from_ref(&*delegate)),
                    Some(&queue),
                    Some(&option(CBCentralManagerOptionShowPowerAlertKey, false)),
                )
            };
            objects = Some(Objects {
                manager,
                delegate,
                manager_proxy: None,
                peripheral_proxy: None,
                scan_session: false,
                owns_connection: true,
            });
        });
        Self {
            queue,
            objects: Arc::new(Mutex::new(objects)),
        }
    }
    pub(super) fn call<T: Send>(
        &self,
        work: impl FnOnce(&Objects) -> Result<T> + Send,
    ) -> Result<T> {
        let mut result = Err(closed());
        self.queue.exec_sync(|| {
            let guard = self.objects.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(o) = guard.as_ref() {
                result = work(o);
            }
        });
        result
    }
    pub fn devices(&self) -> Result<Vec<Peripheral>> {
        self.call(|o| {
            // SAFETY: These literals are valid service UUIDs and the manager is on its queue.
            unsafe {
                let uuids = [
                    "FF00",
                    "49535343-FE7D-4AE5-8FA9-9FAFD205E455",
                    "6E400001-B5A3-F393-E0A9-E50E24DCCA9E",
                ]
                .map(|s| CBUUID::UUIDWithString(&NSString::from_str(s)));
                Ok(o.manager
                    .retrieveConnectedPeripheralsWithServices(&NSArray::from_retained_slice(&uuids))
                    .to_vec()
                    .iter()
                    .map(|p| peripheral::snapshot(p))
                    .collect())
            }
        })
    }
    pub fn scan(&self) -> Result<()> {
        self.scan_filtered(0)
    }
    pub(super) fn scan_filtered(&self, services: usize) -> Result<()> {
        self.call(|o| {
            // SAFETY: The manager runs on its private queue; the duplicate option expects NSNumber.
            unsafe {
                if o.manager_proxy
                    .as_ref()
                    .is_some_and(|proxy| !proxy.begin_scan(o.manager.isScanning()))
                {
                    return Ok(());
                }
                o.manager.scanForPeripheralsWithServices_options(
                    (services as *const NSArray<CBUUID>).as_ref(),
                    Some(&option(CBCentralManagerScanOptionAllowDuplicatesKey, true)),
                );
            }
            Ok(())
        })
    }
    pub fn connect(&self, id: &str) -> Result<()> {
        self.call(|o| {
            let uuid = NSUUID::initWithUUIDString(NSUUID::alloc(), &NSString::from_str(id))
                .ok_or_else(|| {
                    Error::new(ErrorCode::InvalidArg, "Invalid peripheral identifier")
                })?;
            // SAFETY: This queue owns the manager. The typed array contains a validated NSUUID.
            unsafe {
                if let Some(p) = o
                    .manager
                    .retrievePeripheralsWithIdentifiers(&NSArray::from_slice(&[&*uuid]))
                    .firstObject()
                {
                    o.delegate.connect(&o.manager, &p);
                } else {
                    o.delegate.ivars().target.replace(Some(id.into()));
                    o.manager.scanForPeripheralsWithServices_options(None, None);
                }
            }
            Ok(())
        })
    }
    fn peripheral<T: Send>(
        &self,
        work: impl FnOnce(&CBPeripheral, &Delegate) -> Result<T> + Send,
    ) -> Result<T> {
        self.call(|objects| objects.with_peripheral(work))
    }
    pub fn services(&self) -> Result<()> {
        self.peripheral(|p, _| {
            // SAFETY: The retained, connected peripheral has this queue's delegate.
            unsafe {
                p.discoverServices(None);
            }
            Ok(())
        })
    }
    pub fn mtu(&self) -> Result<usize> {
        self.peripheral(|p, _| {
            // SAFETY: Read the current limit from the queue owning this peripheral.
            Ok(unsafe {
                p.maximumWriteValueLengthForType(CBCharacteristicWriteType::WithoutResponse)
            } + 3)
        })
    }
    pub fn rssi(&self) -> Result<()> {
        self.peripheral(|p, _| {
            // SAFETY: The delegate receives the corresponding read on this queue.
            unsafe {
                p.readRSSI();
            }
            Ok(())
        })
    }
    pub fn read(&self, index: usize, policy: Option<BleReadPolicy>) -> Result<BleReadOperation> {
        let (reply, result) = std::sync::mpsc::channel();
        self.call(move |objects| {
            if policy.is_some() {
                objects.require_exclusive_delegate()?;
            }
            objects.with_peripheral(|p, d| {
                let c = d
                    .ivars()
                    .handles
                    .borrow()
                    .get(index)
                    .cloned()
                    .ok_or_else(closed)?;
                // SAFETY: discovery retained this characteristic on the peripheral's owner queue.
                let notifying = unsafe { c.isNotifying() };
                let action = d
                    .ivars()
                    .reads
                    .borrow_mut()
                    .begin(index, notifying, policy, reply)?;
                d.apply(index, p, &c, action);
                Ok(())
            })
        })?;
        Ok(BleReadOperation::from_receiver(result))
    }

    pub fn read_with_control(
        &self,
        index: usize,
        matcher: Option<BleReadMatcher>,
        control: &BleReadControl,
    ) -> Result<BleReadOperation> {
        control.queue()?;
        let read = control.clone();
        let objects = self.objects.clone();
        self.queue.exec_async(move || {
            let objects = objects.lock().unwrap_or_else(|e| e.into_inner());
            let started = (|| {
                let objects = objects.as_ref().ok_or_else(closed)?;
                objects.require_exclusive_delegate()?;
                objects.with_peripheral(|p, d| {
                    let c = d
                        .ivars()
                        .handles
                        .borrow()
                        .get(index)
                        .cloned()
                        .ok_or_else(closed)?;
                    // SAFETY: the retained characteristic belongs to this peripheral on its queue.
                    let (properties, notifying) = unsafe { (c.properties(), c.isNotifying()) };
                    if !properties.contains(CBCharacteristicProperties::Read) {
                        return Err(Error::new(
                            ErrorCode::Unsupported,
                            "Characteristic is not readable",
                        ));
                    }
                    let action = d.ivars().reads.borrow_mut().begin_controlled(
                        index,
                        notifying,
                        matcher,
                        read.clone(),
                    )?;
                    d.apply(index, p, &c, action);
                    Ok(())
                })
            })();
            if let Err(error) = started {
                read.complete(Err(error));
            }
        });
        Ok(BleReadOperation::controlled(control.clone()))
    }

    pub fn subscribe(&self, index: usize, arm: impl FnOnce() + Send) -> Result<()> {
        self.peripheral(|p, d| {
            let c = d
                .ivars()
                .handles
                .borrow()
                .get(index)
                .cloned()
                .ok_or_else(closed)?;
            d.ivars().reads.borrow_mut().begin_subscription(index)?;
            arm();
            // SAFETY: The handle came from characteristic discovery on this peripheral.
            unsafe {
                p.setNotifyValue_forCharacteristic(true, &c);
            }
            Ok(())
        })
    }
    pub fn write(
        &self,
        index: usize,
        response: bool,
        data: &[u8],
        control: Option<&WriteControl>,
    ) -> Result<usize> {
        if let Some(control) = control {
            control.check()?;
        }
        let op = Arc::new(Completion::new(control.cloned()));
        self.dispatch_write(index, response, data, op, control.is_some(), None)
    }
    pub fn write_tracked(
        &self,
        index: usize,
        response: bool,
        data: &[u8],
        cutoff: &allblue_core::WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        cutoff.check()?;
        let op = Arc::new(Completion::with_interrupt(Some(
            crate::write_interrupt::Interrupt::Channel(cutoff.clone()),
        )));
        self.dispatch_write(index, response, data, op, false, Some(submitted))
    }
    fn dispatch_write(
        &self,
        index: usize,
        response: bool,
        data: &[u8],
        completion: Arc<Completion>,
        exclusive: bool,
        submitted: Option<&(dyn Fn() + Sync)>,
    ) -> Result<usize> {
        let request = Write {
            index,
            response,
            data: data.to_vec(),
            completion: completion.clone(),
        };
        let objects = self.objects.clone();
        let completion_error = completion.clone();
        self.queue.exec_async(move || {
            let objects = objects.lock().unwrap_or_else(|e| e.into_inner());
            let result = (|| {
                let objects = objects.as_ref().ok_or_else(closed)?;
                if exclusive {
                    objects.require_exclusive_delegate()?;
                }
                objects.with_peripheral(|peripheral, delegate| {
                    delegate.queue_write(peripheral, request);
                    Ok(())
                })
            })();
            if let Err(error) = result {
                completion_error.finish(Err(error));
            }
        });
        let result = match submitted {
            Some(callback) => completion.wait_tracked(callback),
            None => completion.wait(),
        };
        if result.is_err() && (exclusive || submitted.is_some()) {
            let objects = self.objects.clone();
            self.queue.exec_async(move || {
                let objects = objects.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(objects) = objects.as_ref() {
                    objects.delegate.resume_writes();
                }
            });
        }
        result
    }
    pub fn close(&self) {
        self.queue.exec_sync(|| {
            let objects = self
                .objects
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            if let Some(o) = objects {
                o.delegate.close_operations(&closed());
                // SAFETY: Unregister weak delegates and cancel on the manager queue, before
                // dropping the last owned references to the manager, peripheral, and delegate.
                unsafe {
                    if let Some(proxy) = &o.manager_proxy {
                        if o.scan_session && proxy.end_scan() && o.manager.isScanning() {
                            o.manager.stopScan();
                        }
                        proxy.detach(&o.manager, &o.delegate);
                        if let Some(p) = o.delegate.ivars().peripheral.take() {
                            if let Some(proxy) = &o.peripheral_proxy {
                                proxy.detach(&p, &o.delegate);
                            }
                            if o.owns_connection {
                                o.manager.cancelPeripheralConnection(&p);
                            }
                        }
                        return;
                    }
                    if o.manager.isScanning() {
                        o.manager.stopScan();
                    }
                    o.manager.setDelegate(None);
                    if let Some(p) = o.delegate.ivars().peripheral.take() {
                        p.setDelegate(None);
                        o.manager.cancelPeripheralConnection(&p);
                    }
                }
            }
        });
    }
}
impl Drop for Central {
    fn drop(&mut self) {
        self.close();
    }
}

/// Read class authorization before creating a manager so observation cannot prompt.
pub(in crate::backend::apple_cb) fn passive_state() -> crate::BleAdapterState {
    use crate::BleAdapterState::*;
    use objc2_core_bluetooth::{CBManager, CBManagerAuthorization};
    if !objc2::available!(macos = 10.15, ios = 13.1, tvos = 13.1, watchos = 6.1) {
        return Unknown;
    }
    // SAFETY: class authorization is available on the checked OS versions.
    match unsafe { CBManager::authorization_class() } {
        CBManagerAuthorization::Denied | CBManagerAuthorization::Restricted => return Unauthorized,
        CBManagerAuthorization::AllowedAlways => {}
        _ => return Unknown,
    }
    let (send, receive) = std::sync::mpsc::channel();
    let manager = Central::new(Arc::new(move |event| {
        if let Event::Power(power) = event {
            let _ = send.send(match power {
                Ok(()) => On,
                Err(e) => match e.code() {
                    ErrorCode::Permission => Unauthorized,
                    ErrorCode::Unsupported => Unsupported,
                    ErrorCode::Io => Off,
                    _ => Unknown,
                },
            });
        }
    }));
    let result = receive
        .recv_timeout(std::time::Duration::from_secs(1))
        .unwrap_or(Unknown);
    manager.close();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    #[test]
    fn controlled_read_expires_while_apple_delegate_queue_is_held() -> Result<()> {
        let queue = DispatchQueue::new("io.allblue.ble.test", None);
        let (entered, waiting) = mpsc::channel();
        let (unblock, held) = mpsc::channel();
        let limit = Duration::from_secs(3);
        queue.exec_async(move || {
            let _ = entered.send(());
            let _ = held.recv_timeout(limit);
        });
        assert!(waiting.recv_timeout(limit).is_ok());

        let central = Central {
            queue,
            objects: Arc::new(Mutex::new(None)),
        };
        let started = Instant::now();
        let control = BleReadControl::new(started + Duration::from_millis(250));
        let result = central.read_with_control(0, None, &control)?.wait(limit);
        assert!(matches!(result, Err(e) if e.code() == ErrorCode::Timeout));
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(unblock.send(()).is_ok());
        Ok(())
    }
}
