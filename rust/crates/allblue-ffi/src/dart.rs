use crate::abi::allblue_channel_t;
use crate::callback::lock;
use allblue_pal::dart;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

type Reply = Arc<dyn Fn(allblue_core::FlowDecision) + Send + Sync>;
struct Flow {
    id: usize,
    context: usize,
    reply: Option<Reply>,
}
static FLOWS: Mutex<Vec<Flow>> = Mutex::new(Vec::new());

#[no_mangle]
pub extern "C" fn allblue_dart_flow_open(context: *mut c_void) -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    lock(&FLOWS).push(Flow {
        id,
        context: context as usize,
        reply: None,
    });
    dart::arm(context, move || {
        lock(&FLOWS).retain(|flow| flow.id != id);
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_flow_bind(id: usize, channel: *mut allblue_channel_t) {
    // SAFETY: binding borrows the open channel and stores only a weak reference.
    let reply = unsafe { &*channel }.core.deferred_flow();
    if let Some(flow) = lock(&FLOWS).iter_mut().find(|flow| flow.id == id) {
        flow.reply = Some(Arc::new(reply));
    }
}

#[no_mangle]
pub extern "C" fn allblue_dart_flow_post(
    bytes: *const u8,
    length: usize,
    _: *mut i32,
    _: *mut i32,
    id: *mut c_void,
) {
    if let Some(flow) = lock(&FLOWS).iter().find(|flow| flow.id == id as usize) {
        dart::send_bytes(flow.context as *mut c_void, bytes, length);
    }
}

#[no_mangle]
pub extern "C" fn allblue_dart_flow_reply(id: usize, credit_delta: i32, mtu: i32) {
    let reply = lock(&FLOWS)
        .iter()
        .find(|flow| flow.id == id)
        .and_then(|flow| flow.reply.clone());
    if let Some(reply) = reply {
        reply(allblue_core::FlowDecision {
            credit_delta,
            new_mtu: usize::try_from(mtu).ok().filter(|n| *n > 0),
        });
    }
}

allblue_pal::dart_exports!(
    allblue_dart_open,
    allblue_dart_close,
    allblue_dart_bell,
    allblue_dart_own
);

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_watch_count(channel: *mut allblue_channel_t) -> usize {
    // SAFETY: the caller holds the channel for the duration of this query.
    unsafe { &*channel }.core.active_watchers()
}

#[no_mangle]
pub extern "C" fn allblue_dart_state(state: i32, context: *mut c_void) {
    dart::send(context, state.into());
}

#[no_mangle]
pub unsafe extern "C" fn allblue_dart_subscriptions(
    context: *mut c_void,
    channel: *mut allblue_channel_t,
    state: u64,
    packets: u64,
) {
    // SAFETY: the registering caller holds a live channel until this call returns.
    let channel = unsafe { &*channel }.core.clone();
    dart::arm(context, move || {
        if packets != 0 {
            let _ = channel.unwatch(packets);
        }
        let _ = channel.unwatch(state);
    });
}
