use crate::abi::*;
use crate::{discovery, watch};
use allblue_pal::dart;
use std::ffi::c_void;
use std::sync::Arc;

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_flow_bind(id: usize, channel: *mut allblue_channel_t) {
    // SAFETY: binding borrows the open channel and stores only a weak reference.
    let reply = unsafe { &*channel }.core.deferred_flow();
    dart::bind(
        id,
        Arc::new(move |credit_delta, mtu| {
            reply(allblue_core::FlowDecision {
                credit_delta,
                new_mtu: usize::try_from(mtu).ok().filter(|n| *n > 0),
            })
        }),
    );
}

#[no_mangle]
pub extern "C" fn allblue_dart_flow_post(
    bytes: *const u8,
    length: usize,
    _: *mut i32,
    _: *mut i32,
    id: *mut c_void,
) {
    dart::send_bytes(id, bytes, length);
}

#[no_mangle]
pub extern "C" fn allblue_dart_flow_reply(id: usize, credit_delta: i32, mtu: i32) {
    dart::reply(id, credit_delta, mtu);
}

allblue_pal::dart_exports!(
    allblue_dart_open,
    allblue_dart_close,
    allblue_dart_bell,
    |run| allblue_core::spawn_worker(Some("dart-ports"), run).is_ok()
);

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_watch_count(channel: *mut allblue_channel_t) -> usize {
    // SAFETY: the caller holds the channel for the duration of this query.
    unsafe { &*channel }.core.active_watchers()
}

extern "C" fn allblue_dart_state(state: i32, context: *mut c_void) {
    dart::send(context, state.into());
}

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_subscriptions(
    context: *mut c_void,
    channel: *mut allblue_channel_t,
    callback: allblue_packet_detail_fn,
) -> i32 {
    let Some(target) = dart::target(context) else {
        return -11;
    };
    let (mut packets, mut state) = (0, 0);
    // SAFETY: the caller holds the channel. The target stays pinned through registration or rollback.
    let channel = unsafe {
        if callback.is_some() {
            let result = watch::allblue_channel_watch_packet_details(
                channel,
                callback,
                target.ptr(),
                &mut packets,
            );
            if result != 0 {
                return result;
            }
        }
        let result = watch::allblue_channel_watch_state(
            channel,
            Some(allblue_dart_state),
            context,
            &mut state,
        );
        if result != 0 {
            if packets != 0 {
                let _ = (*channel).core.unwatch(packets);
            }
            return result;
        }
        (*channel).core.clone()
    };
    dart::arm(
        context,
        Box::new(move || {
            if packets != 0 {
                let _ = channel.unwatch(packets);
            }
            let _ = channel.unwatch(state);
        }),
    );
    0
}

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_watch(
    channel: *mut allblue_channel_t,
    capacity: usize,
    context: *mut c_void,
    out: *mut *mut allblue_watcher_t,
) -> i32 {
    // SAFETY: the caller provides a live channel and writable slot. The port owns successful opens.
    unsafe {
        let result =
            watch::allblue_watcher_open(channel, capacity, Some(allblue_dart_bell), context, out);
        dart::finish(context, result, out, watch::allblue_watcher_close)
    }
}

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_discovery(
    transport: i32,
    capacity: usize,
    interactive: u8,
    control: *const crate::transport::allblue_open_control_t,
    context: *mut c_void,
    out: *mut *mut allblue_discover_watcher_t,
) -> i32 {
    // SAFETY: control and output are borrowed for this call. Successful ownership moves to the port.
    unsafe {
        let result = discovery::allblue_discover_watcher_open_with_access(
            transport,
            capacity,
            interactive,
            control,
            Some(allblue_dart_bell),
            context,
            out,
        );
        dart::finish(
            context,
            result,
            out,
            discovery::allblue_discover_watcher_close,
        )
    }
}

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_classic(
    cached: u8,
    complete: allblue_doorbell_fn,
    callback: allblue_discover_fn,
    context: *mut c_void,
    out: *mut *mut allblue_discoverer_t,
) -> i32 {
    let Some(target) = dart::target(context) else {
        return -11;
    };
    // SAFETY: target pins the C callback context through startup and any immediate stop.
    unsafe {
        let result = discovery::allblue_discover_classic(
            cached,
            complete,
            None,
            callback,
            target.ptr(),
            out,
        );
        dart::finish(context, result, out, discovery::allblue_discover_stop)
    }
}

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_net(
    opts: *const crate::net_abi::allblue_net_discovery_options_t,
    interactive: u8,
    callback: crate::net_abi::allblue_net_device_fn,
    context: *mut c_void,
    out: *mut *mut allblue_discoverer_t,
) -> i32 {
    let Some(target) = dart::target(context) else {
        return -11;
    };
    // SAFETY: the options are borrowed. The local target pins both callback contexts through startup.
    unsafe {
        let result = crate::net::allblue_discover_net_with_access(
            opts,
            interactive,
            std::ptr::null(),
            callback,
            target.ptr(),
            out,
        );
        dart::finish(context, result, out, discovery::allblue_discover_stop)
    }
}
