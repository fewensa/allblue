use crate::abi::*;
use crate::boundary::*;
use allblue_core::Watcher;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[no_mangle]
pub unsafe extern "C" fn allblue_channel_watch(
    ch: *mut allblue_channel_t,
    cb: allblue_watch_data_fn,
    user_data: *mut c_void,
    out_watch_id: *mut u64,
) -> allblue_status_t {
    status(|| {
        let cb = cb.ok_or_else(|| invalid("Missing data callback"))?;
        let ctx = Context(user_data);
        // SAFETY: caller provides a live handle and a writable ID slot.
        unsafe {
            output(out_watch_id, 0)?;
            let id = handle(ch)?
                .core
                .watch_with_callback(Box::new(move |bytes| {
                    cb(bytes.as_ptr(), bytes.len(), ctx.ptr())
                }))?;
            output(out_watch_id, id)
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_watch_state(
    ch: *mut allblue_channel_t,
    cb: allblue_watch_state_fn,
    user_data: *mut c_void,
    out_watch_id: *mut u64,
) -> allblue_status_t {
    status(|| {
        let cb = cb.ok_or_else(|| invalid("Missing state callback"))?;
        let ctx = Context(user_data);
        // SAFETY: caller provides a live handle and a writable ID slot.
        unsafe {
            output(out_watch_id, 0)?;
            let id = handle(ch)?
                .core
                .watch_state_with_callback(Box::new(move |state| cb(state as i32, ctx.ptr())))?;
            output(out_watch_id, id)
        }
    })
}
/// External unwatch drains callbacks. Self-unwatch permits the active callback stack to unwind.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_unwatch(
    ch: *mut allblue_channel_t,
    watch_id: u64,
) -> allblue_status_t {
    // SAFETY: caller holds the channel through unregistration.
    status(|| unsafe { handle(ch)? }.core.unwatch(watch_id))
}
pub struct WatcherHandle {
    watcher: Watcher,
    enabled: Arc<AtomicBool>,
}
#[no_mangle]
pub unsafe extern "C" fn allblue_watcher_open(
    ch: *mut allblue_channel_t,
    queue_capacity: usize,
    on_readable: allblue_doorbell_fn,
    user_data: *mut c_void,
    out_watcher: *mut *mut allblue_watcher_t,
) -> allblue_status_t {
    status(|| {
        let (enabled, cb) = doorbell(on_readable, Context(user_data));
        // SAFETY: caller supplies a live channel and writable output slot.
        unsafe {
            output(out_watcher, std::ptr::null_mut())?;
            let watcher = handle(ch)?.core.open_doorbell_watcher(queue_capacity, cb)?;
            output(
                out_watcher,
                Box::into_raw(Box::new(WatcherHandle { watcher, enabled })),
            )
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_watcher_try_read(
    watcher: *mut allblue_watcher_t,
    buf: *mut u8,
    cap: usize,
    out_read: *mut usize,
) -> allblue_status_t {
    status(|| {
        // SAFETY: caller borrows the watcher and supplies disjoint writable outputs.
        unsafe {
            output(out_read, 0)?;
            let n = handle(watcher)?.watcher.try_read(buffer(buf, cap)?)?;
            output(out_read, n)
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn allblue_watcher_close(p: *mut allblue_watcher_t) {
    if !p.is_null() {
        guard((), || {
            // SAFETY: caller releases this live allocation once. Drain before reclaiming storage.
            unsafe {
                let w = handle(p)?;
                w.enabled.store(false, Ordering::Release);
                w.watcher.close();
                drop(Box::from_raw(p));
            }
            Ok(())
        });
    }
}
