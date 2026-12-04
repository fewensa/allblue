use super::{protocol, validate_protocol};
use allblue_core::{Error, ErrorCode, Result};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_external_accessory::{EAAccessoryManager, EABluetoothAccessoryPickerErrorDomain};
use objc2_foundation::NSError;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

// The system provides one picker and no programmatic dismissal. Retain the slot
// until its completion even if the caller's deadline expires while UI is visible.
static PRESENTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn show(timeout: Duration) -> Result<()> {
    if MainThreadMarker::new().is_some() {
        return Err(Error::new(
            ErrorCode::Busy,
            "Run the blocking picker request off the main thread",
        ));
    }
    validate_protocol(None, &protocol::declared())?;
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Picker deadline overflow"))?;
    let (send, receive) = mpsc::sync_channel(1);
    DispatchQueue::main().exec_async(move || {
        if Instant::now() >= deadline {
            let _ = send.send(Err(Error::timeout()));
            return;
        }
        if PRESENTED.swap(true, Ordering::AcqRel) {
            let _ = send.send(Err(Error::new(
                ErrorCode::Busy,
                "Accessory picker already visible",
            )));
            return;
        }
        let callback = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: ExternalAccessory supplies a borrowed NSError or nil for this invocation.
            let error = unsafe {
                error.as_ref().map(|e| {
                    (
                        &*e.domain() == EABluetoothAccessoryPickerErrorDomain,
                        e.code(),
                    )
                })
            };
            PRESENTED.store(false, Ordering::Release);
            let _ = send.try_send(crate::accessory::picker_result(error));
        });
        // SAFETY: EA copies the escaping completion block and receives it on the app's main thread.
        unsafe {
            EAAccessoryManager::sharedAccessoryManager()
                .showBluetoothAccessoryPickerWithNameFilter_completion(
                    None,
                    RcBlock::as_ptr(&callback) as *mut _,
                );
        }
    });
    receive
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => Error::timeout(),
            mpsc::RecvTimeoutError::Disconnected => Error::disconnected(),
        })?
}
