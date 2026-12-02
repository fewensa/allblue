use super::super::{adapter::Session, connection::Connection, state::State};
use super::{
    central::{Central, Objects},
    delegate::Delegate,
    Event,
};
use crate::{Advertisement, BleChannelDriver, BleEndpoint};
use allblue_core::{Channel, DiscoveryBackend, Error, ErrorCode, Result};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::{runtime::ProtocolObject, DefinedClass, Message};
use objc2_core_bluetooth::{CBCentralManager, CBManagerState, CBPeripheral, CBPeripheralState};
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
    // SAFETY: queue lifetime and serial execution are part of the caller contract.
    let queue = unsafe { queue(q)? };
    let state = State::new(None)?;
    let events = state.clone();
    let central = Central::on_queue(queue, Arc::new(move |e| events.event(e)), Some(callback));
    let session = Session { state, central };
    session.state.wait(None, |p| p.powered.then_some(Ok(())))?;
    session.central.scan()?;
    Ok(Box::new(session))
}

/// # Safety
/// Supply a dedicated idle manager and its peripheral, with nil delegates.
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
                if manager.delegate().is_some() || p.delegate().is_some() || manager.isScanning() {
                    return Err(Error::new(
                        ErrorCode::Busy,
                        "CoreBluetooth delegates in use",
                    ));
                }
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
                manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                if connected {
                    delegate.ivars().peripheral.replace(Some(p.retain()));
                    p.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                    delegate.emit(Event::Connected(Ok(())));
                } else {
                    delegate.connect(manager, p);
                }
                Ok(Objects {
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
            objects: Mutex::new(Some(objects)),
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
