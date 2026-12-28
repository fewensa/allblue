use crate::abi::*;
use crate::boundary::*;
use crate::callback::Callbacks;
use allblue_core::Watcher;
use std::ffi::c_void;
use std::sync::Arc;

#[no_mangle]
pub unsafe extern "C" fn allblue_channel_watch(
    ch: *mut allblue_channel_t,
    cb: allblue_watch_data_fn,
    user_data: *mut c_void,
    out_watch_id: *mut u64,
) -> allblue_status_t {
    // SAFETY: forward the channel, callback context, and output slot.
    unsafe { allblue_channel_watch_with_end(ch, cb, None, user_data, out_watch_id) }
}

/// Like allblue_channel_watch, with an optional callback after queued data callbacks on disconnect.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_watch_with_end(
    ch: *mut allblue_channel_t,
    cb: allblue_watch_data_fn,
    on_end: allblue_doorbell_fn,
    user_data: *mut c_void,
    out_watch_id: *mut u64,
) -> allblue_status_t {
    status(|| {
        let cb = cb.ok_or_else(|| invalid("Missing data callback"))?;
        let ctx = Context(user_data);
        // SAFETY: caller provides a live handle and a writable ID slot.
        unsafe {
            output(out_watch_id, 0)?;
            let id = handle(ch)?.core.watch_packet_details_with_end(
                Box::new(move |bytes, meta| {
                    if meta.kind == allblue_core::PacketKind::Data && !bytes.is_empty() {
                        cb(bytes.as_ptr(), bytes.len(), ctx.ptr());
                    }
                }),
                end_callback(on_end, ctx),
            )?;
            output(out_watch_id, id)
        }
    })
}
/// Legacy data-packet callback. Use allblue_channel_watch_packet_details for tagged flow-control frames.
/// Both UUIDs are NULL for packets without a BLE source. Unregister using allblue_channel_unwatch.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_watch_packets(
    ch: *mut allblue_channel_t,
    cb: allblue_packet_watcher_t,
    user_data: *mut c_void,
    out_watch_id: *mut u64,
) -> allblue_status_t {
    status(|| {
        let cb = cb.ok_or_else(|| invalid("Missing packet callback"))?;
        let ctx = Context(user_data);
        // SAFETY: caller provides a live handle and a writable ID slot.
        unsafe {
            output(out_watch_id, 0)?;
            let id =
                handle(ch)?
                    .core
                    .watch_packets_with_callback(Box::new(move |bytes, source| {
                        let ids = source.map(|s| {
                            (
                                uuid_string(s.service_uuid),
                                uuid_string(s.characteristic_uuid),
                            )
                        });
                        let (service, characteristic) = ids
                            .as_ref()
                            .map_or((std::ptr::null(), std::ptr::null()), |(s, c)| {
                                (s.as_ptr().cast(), c.as_ptr().cast())
                            });
                        cb(
                            bytes.as_ptr(),
                            bytes.len(),
                            service,
                            characteristic,
                            ctx.ptr(),
                        )
                    }))?;
            output(out_watch_id, id)
        }
    })
}

/// Packet callbacks include BLE flow-control frames. Data and UUIDs are borrowed until return.
/// Both UUIDs are NULL for packets without a BLE source. Unregister using allblue_channel_unwatch.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_watch_packet_details(
    ch: *mut allblue_channel_t,
    cb: allblue_packet_detail_fn,
    user_data: *mut c_void,
    out_watch_id: *mut u64,
) -> allblue_status_t {
    // SAFETY: forward the channel, callback context, and output slot.
    unsafe { allblue_channel_watch_packet_details_with_end(ch, cb, None, user_data, out_watch_id) }
}

/// Like allblue_channel_watch_packet_details, with an optional callback after queued packets on disconnect.
#[no_mangle]
pub unsafe extern "C" fn allblue_channel_watch_packet_details_with_end(
    ch: *mut allblue_channel_t,
    cb: allblue_packet_detail_fn,
    on_end: allblue_doorbell_fn,
    user_data: *mut c_void,
    out_watch_id: *mut u64,
) -> allblue_status_t {
    status(|| {
        let cb = cb.ok_or_else(|| invalid("Missing packet callback"))?;
        let ctx = Context(user_data);
        // SAFETY: caller provides a live handle and a writable ID slot.
        unsafe {
            output(out_watch_id, 0)?;
            let id = handle(ch)?.core.watch_packet_details_with_end(
                Box::new(move |bytes, meta| {
                    let ids = meta.source.map(|s| {
                        (
                            uuid_string(s.service_uuid),
                            uuid_string(s.characteristic_uuid),
                        )
                    });
                    let (service, characteristic) = ids
                        .as_ref()
                        .map_or((std::ptr::null(), std::ptr::null()), |(s, c)| {
                            (s.as_ptr().cast(), c.as_ptr().cast())
                        });
                    let remote_ip = meta
                        .remote
                        .and_then(|a| std::ffi::CString::new(a.ip().to_string()).ok());
                    let source = meta
                        .remote
                        .and_then(|a| std::ffi::CString::new(a.to_string()).ok());
                    cb(
                        &allblue_packet_detail_t {
                            data: bytes.as_ptr(),
                            length: bytes.len(),
                            service_uuid: service,
                            characteristic_uuid: characteristic,
                            kind: meta.kind as u8,
                            remote_ip: remote_ip.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                            source: source.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                            remote_port: meta.remote.map_or(0, |a| a.port()),
                        },
                        ctx.ptr(),
                    );
                }),
                end_callback(on_end, ctx),
            )?;
            output(out_watch_id, id)
        }
    })
}

fn end_callback(cb: allblue_doorbell_fn, ctx: Context) -> Option<Box<dyn Fn() + Send + Sync>> {
    cb.map(|cb| Box::new(move || cb(ctx.ptr())) as Box<dyn Fn() + Send + Sync>)
}

fn uuid_string(uuid: u128) -> [u8; 37] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = [0; 37];
    let mut n = 0;
    for (i, c) in text[..36].iter_mut().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            *c = b'-';
        } else {
            *c = HEX[((uuid >> (124 - 4 * n)) & 15) as usize];
            n += 1;
        }
    }
    text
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
    calls: Arc<Callbacks>,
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
        let (calls, cb) = doorbell(on_readable, Context(user_data));
        // SAFETY: caller supplies a live channel and writable output slot.
        unsafe {
            output(out_watcher, std::ptr::null_mut())?;
            let watcher = handle(ch)?
                .core
                .open_doorbell_watcher(queue_capacity, cb)
                .inspect_err(|_| calls.stop())?;
            output(
                out_watcher,
                Box::into_raw(Box::new(WatcherHandle { watcher, calls })),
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
                w.calls.stop();
                w.watcher.close();
                drop(Box::from_raw(p));
            }
            Ok(())
        });
    }
}
