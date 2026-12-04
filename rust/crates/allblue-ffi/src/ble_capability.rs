use crate::{abi::*, boundary::*};
#[cfg(feature = "ble")]
use allblue_ble::{BleAdapterState, BleChannel, BleMtu, BleObserver};
use allblue_core::{Error, ErrorCode, Result};
#[cfg(feature = "ble")]
use std::time::Duration;

pub enum Observer {
    #[cfg(feature = "ble")]
    State(BleObserver<BleAdapterState>),
    #[cfg(feature = "ble")]
    Mtu(BleObserver<BleMtu>),
    #[cfg(not(feature = "ble"))]
    UnsupportedState(std::sync::atomic::AtomicBool),
}

fn unsupported() -> Error {
    Error::new(ErrorCode::Unsupported, "Expected BLE capability")
}

#[cfg(feature = "ble")]
fn channel(ch: *const allblue_channel_t) -> Result<BleChannel> {
    // SAFETY: all callers borrow a live handle during this call.
    BleChannel::from_channel(&unsafe { handle(ch)? }.core).ok_or_else(unsupported)
}
#[cfg(feature = "ble")]
impl From<BleMtu> for allblue_ble_mtu_t {
    fn from(m: BleMtu) -> Self {
        Self {
            att_mtu: m.att_mtu.unwrap_or(0) as u32,
            max_write_payload: m.max_write_payload.unwrap_or(0) as u32,
            peer_limit: m.peer_limit.unwrap_or(0) as u32,
            effective_payload: m.effective_payload as u32,
        }
    }
}

/// Passive snapshot: 0 unknown, 1 on, 2 off, 3 unauthorized, 4 unsupported.
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_adapter_state(out: *mut i32) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "ble")]
        let state = allblue_ble::adapter_state()? as i32;
        #[cfg(not(feature = "ble"))]
        let state = 4;
        // SAFETY: out denotes writable storage.
        unsafe { output(out, state) }
    })
}

/// Snapshot of the live BLE connection. Zero marks an unavailable limit.
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_mtu(
    ch: *const allblue_channel_t,
    out: *mut allblue_ble_mtu_t,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "ble")]
        // SAFETY: out denotes writable storage and ch is borrowed through this operation.
        unsafe {
            output(out, channel(ch)?.mtu()?.into())
        }
        #[cfg(not(feature = "ble"))]
        {
            let _ = (ch, out);
            Err(unsupported())
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_ble_profile_info(
    ch: *const allblue_channel_t,
    out: *mut allblue_ble_profile_info_t,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "ble")]
        {
            let p = channel(ch)?.profile_info()?;
            let uuid = |v: Option<allblue_ble::Uuid>| {
                let mut bytes = [0; 37];
                if let Some(value) = v {
                    for (target, b) in bytes.iter_mut().zip(value.to_string().bytes()) {
                        *target = b as _;
                    }
                }
                bytes
            };
            // SAFETY: out denotes a distinct writable output structure.
            unsafe {
                output(
                    out,
                    allblue_ble_profile_info_t {
                        service_uuid: uuid(Some(p.service_uuid)),
                        write_uuid: uuid(Some(p.write_uuid)),
                        notify_uuid: uuid(p.notify_uuid),
                        flow_uuid: uuid(p.flow_uuid),
                        write_with_response: i32::from(
                            p.write_property == allblue_ble::WritePropertyMode::WithResponse,
                        ),
                        write_mode: p.write_mode as i32,
                    },
                )
            }
        }
        #[cfg(not(feature = "ble"))]
        {
            let _ = (ch, out);
            Err(unsupported())
        }
    })
}

fn observer(
    out: *mut *mut Observer,
    create: impl FnOnce() -> Result<Observer>,
) -> allblue_status_t {
    status(|| {
        // SAFETY: callers provide a writable handle slot; ownership transfers only on success.
        unsafe {
            output(out, std::ptr::null_mut())?;
            output(out, Box::into_raw(Box::new(create()?)))
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_watch_adapter_state(
    out: *mut *mut allblue_ble_observer_t,
) -> allblue_status_t {
    observer(out, || {
        #[cfg(feature = "ble")]
        {
            allblue_ble::watch_adapter_state().map(Observer::State)
        }
        #[cfg(not(feature = "ble"))]
        {
            Ok(Observer::UnsupportedState(false.into()))
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_watch_mtu(
    ch: *const allblue_channel_t,
    out: *mut *mut allblue_ble_observer_t,
) -> allblue_status_t {
    observer(out, || {
        #[cfg(feature = "ble")]
        {
            channel(ch)?.watch_mtu().map(Observer::Mtu)
        }
        #[cfg(not(feature = "ble"))]
        {
            let _ = ch;
            Err(unsupported())
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_ble_adapter_state_next(
    w: *const allblue_ble_observer_t,
    timeout_ms: u32,
    out: *mut i32,
) -> allblue_status_t {
    status(|| {
        // SAFETY: owner retains observer until this call returns; out is distinct.
        unsafe {
            let value = match handle(w)? {
                #[cfg(feature = "ble")]
                Observer::State(s) => s.next(Duration::from_millis(timeout_ms.into()))? as i32,
                #[cfg(feature = "ble")]
                _ => return Err(invalid("Expected adapter state observer")),
                #[cfg(not(feature = "ble"))]
                Observer::UnsupportedState(done) => {
                    let _ = timeout_ms;
                    if done.swap(true, std::sync::atomic::Ordering::AcqRel) {
                        return Err(Error::cancelled("Observation ended"));
                    }
                    4
                }
            };
            output(out, value)
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn allblue_ble_mtu_next(
    w: *const allblue_ble_observer_t,
    timeout_ms: u32,
    out: *mut allblue_ble_mtu_t,
) -> allblue_status_t {
    status(|| {
        #[cfg(feature = "ble")]
        // SAFETY: owner retains observer until this call returns; out is distinct.
        unsafe {
            let Observer::Mtu(s) = handle(w)? else {
                return Err(invalid("Expected MTU observer"));
            };
            output(
                out,
                s.next(Duration::from_millis(timeout_ms.into()))?.into(),
            )
        }
        #[cfg(not(feature = "ble"))]
        {
            let _ = (w, timeout_ms, out);
            Err(unsupported())
        }
    })
}

/// Cancel across threads. Wait for in-flight next calls to return before freeing.
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_observer_cancel(w: *const allblue_ble_observer_t) {
    // SAFETY: caller provides a live handle or NULL.
    if let Some(w) = unsafe { w.as_ref() } {
        match w {
            #[cfg(feature = "ble")]
            Observer::State(s) => s.cancel(),
            #[cfg(feature = "ble")]
            Observer::Mtu(s) => s.cancel(),
            #[cfg(not(feature = "ble"))]
            Observer::UnsupportedState(done) => {
                done.store(true, std::sync::atomic::Ordering::Release)
            }
        }
    }
}
#[no_mangle]
pub unsafe extern "C" fn allblue_ble_observer_free(w: *mut allblue_ble_observer_t) {
    if !w.is_null() {
        // SAFETY: caller releases the owned observer exactly once after outstanding operations return.
        drop(unsafe { Box::from_raw(w) });
    }
}
