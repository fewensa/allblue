use super::super::{adapter::Session, connection::Connection, state::State};
use super::{
    central::{Central, Objects},
    delegate::Delegate,
    Event,
};
use crate::{Advertisement, BleChannelDriver, BleEndpoint};
use allblue_core::{Channel, DiscoveryBackend, Error, ErrorCode, Result};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::{DefinedClass, Message};
use objc2_core_bluetooth::{
    CBCentralManager, CBCentralManagerDelegate, CBManagerState, CBPeripheral, CBPeripheralState,
};
use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::{Arc, Mutex},
    time::Instant,
};

pub type NativeScan = Arc<dyn Fn(Advertisement, *mut c_void, *mut c_void) + Send + Sync>;

fn argument() -> Error {
    Error::new(ErrorCode::InvalidArg, "Invalid CoreBluetooth handle")
}

unsafe fn queue(p: *mut c_void) -> Result<DispatchRetained<DispatchQueue>> {
    let ptr = NonNull::new(p.cast()).ok_or_else(argument)?;
    // SAFETY: caller provides a live serial dispatch queue for this manager.
    Ok(unsafe { DispatchRetained::retain(ptr) })
}

/// # Safety
/// Supply a live serial queue and call from outside it. The callback borrows
/// its native objects only until it returns, and must never block that queue.
pub unsafe fn scan_native(
    q: *mut c_void,
    callback: NativeScan,
) -> Result<Box<dyn DiscoveryBackend>> {
    // SAFETY: forwarded private manager and empty filter meet scan_shared's contract.
    unsafe { scan_shared(q, std::ptr::null_mut(), std::ptr::null_mut(), callback) }
}

/// # Safety
/// Supply a live manager and its serial queue together, or a null manager for
/// a private scan. The optional NSArray<CBUUID *> stays live until return.
pub unsafe fn scan_shared(
    q: *mut c_void,
    manager: *mut c_void,
    services: *mut c_void,
    callback: NativeScan,
) -> Result<Box<dyn DiscoveryBackend>> {
    let queue = if q.is_null() && manager.is_null() {
        DispatchQueue::new("io.allblue.ble", None)
    } else {
        // SAFETY: a shared manager requires its real delegate queue.
        unsafe { queue(q)? }
    };
    let state = State::new(None)?;
    let events = state.clone();
    let manager = manager as usize;
    let services = services as usize;
    let central = if manager == 0 {
        Central::on_queue(queue, Arc::new(move |e| events.event(e)), Some(callback))
    } else {
        let mut objects = None;
        queue.exec_sync(|| {
            // SAFETY: caller keeps both typed objects live until synchronous dispatch returns.
            unsafe {
                use objc2_core_bluetooth::CBUUID;
                use objc2_foundation::NSArray;
                let manager = &*(manager as *const CBCentralManager);
                let filter: Vec<crate::Uuid> = (services as *const NSArray<CBUUID>)
                    .as_ref()
                    .into_iter()
                    .flat_map(|ids| ids.iter())
                    .filter_map(|u| u.UUIDString().to_string().parse().ok())
                    .collect();
                let scan: NativeScan = Arc::new(move |ad, p, dict| {
                    if filter.is_empty()
                        || ad
                            .detail
                            .service_uuids
                            .iter()
                            .any(|s| s.parse().is_ok_and(|id| filter.contains(&id)))
                    {
                        callback(ad, p, dict);
                    }
                });
                let delegate = Delegate::new(Arc::new(move |e| events.event(e)), Some(scan));
                let proxy = super::proxy::Proxy::attach(manager, &delegate);
                // An existing manager need not emit a fresh state change for this delegate.
                delegate.centralManagerDidUpdateState(manager);
                objects = Some(Objects {
                    manager: manager.retain(),
                    delegate,
                    manager_proxy: Some(proxy),
                    peripheral_proxy: None,
                    scan_session: true,
                    owns_connection: false,
                });
            }
        });
        Central {
            queue,
            objects: Arc::new(Mutex::new(objects)),
        }
    };
    let session = Session { state, central };
    session.state.wait(None, |p| p.powered.then_some(Ok(())))?;
    session.central.scan_filtered(services)?;
    Ok(Box::new(session))
}

/// # Safety
/// Supply a powered-on manager and its peripheral. Existing delegates are forwarded.
/// The supplied queue must be the manager's actual serial delegate queue.
/// Keep both objects live through open and invoke blocking operations off the queue.
pub unsafe fn open_native(
    q: *mut c_void,
    manager: *mut c_void,
    peripheral: *mut c_void,
    endpoint: BleEndpoint,
) -> Result<Channel> {
    // SAFETY: caller supplies this manager's serial dispatch queue.
    let queue = unsafe { queue(q)? };
    if manager.is_null() || peripheral.is_null() {
        return Err(argument());
    }
    let deadline = Instant::now()
        .checked_add(endpoint.connect_timeout)
        .ok_or_else(argument)?;
    let state = State::new(None)?;
    let events = state.clone();
    // Only opaque addresses cross the queue. Access to Objective-C objects is confined to it.
    let (manager, peripheral) = (manager as usize, peripheral as usize);
    let mut objects = Err(argument());
    queue.exec_sync(|| {
        objects = (|| {
            // SAFETY: caller keeps both typed objects live through the synchronous dispatch.
            unsafe {
                let manager = &*(manager as *const CBCentralManager);
                let p = &*(peripheral as *const CBPeripheral);
                if manager.state() != CBManagerState::PoweredOn {
                    return Err(Error::new(
                        ErrorCode::Io,
                        "Bluetooth adapter is unavailable",
                    ));
                }
                let connected = match p.state() {
                    CBPeripheralState::Connected => true,
                    CBPeripheralState::Disconnected => false,
                    _ => return Err(Error::new(ErrorCode::Busy, "Peripheral is transitioning")),
                };
                let delegate = Delegate::new(Arc::new(move |e| events.event(e)), None);
                delegate.ivars().peripheral.replace(Some(p.retain()));
                let manager_proxy = Some(super::proxy::Proxy::attach(manager, &delegate));
                let peripheral_proxy = Some(super::proxy::Proxy::attach(p, &delegate));
                if connected {
                    delegate.emit(Event::Connected(Ok(())));
                } else {
                    manager.connectPeripheral_options(p, None);
                }
                Ok(Objects {
                    manager_proxy,
                    peripheral_proxy,
                    scan_session: false,
                    owns_connection: !connected,
                    manager: manager.retain(),
                    delegate,
                })
            }
        })()
    });
    let objects = objects?;
    let session = Session {
        state,
        central: Central {
            queue,
            objects: Arc::new(Mutex::new(Some(objects))),
        },
    };
    session.state.wait(Some(deadline), |p| p.connected.take())?;
    BleChannelDriver::open_connection(Arc::new(Connection::new(session)), endpoint)
}

impl Central {
    pub fn handles(&self) -> Result<(*mut c_void, *mut c_void)> {
        let (manager, peripheral) = self.call(|o| {
            let p = o.delegate.ivars().peripheral.borrow();
            let p = p.as_deref().ok_or_else(Error::disconnected)?;
            Ok((
                std::ptr::from_ref(&*o.manager) as usize,
                std::ptr::from_ref(p) as usize,
            ))
        })?;
        Ok((manager as *mut c_void, peripheral as *mut c_void))
    }
}
