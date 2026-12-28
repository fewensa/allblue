use crate::abi::*;
use crate::{discovery, watch};
use std::ffi::c_void;

allblue_pal::dart_exports!(
    allblue_hid_dart_open,
    allblue_hid_dart_close,
    allblue_hid_dart_bell,
    |run| std::thread::Builder::new()
        .name("dart-ports".into())
        .spawn(run)
        .is_ok()
);

#[no_mangle]
pub unsafe extern "C" fn allblue_hid_dart_watch(
    device: *mut allblue_hid_device_t,
    capacity: usize,
    context: *mut c_void,
    out: *mut *mut allblue_hid_watcher_t,
) -> i32 {
    // SAFETY: the caller borrows a live device and slot. The port owns the returned queue.
    unsafe {
        let result = watch::allblue_hid_watcher_open(
            device,
            capacity,
            Some(allblue_hid_dart_bell),
            context,
            out,
        );
        allblue_pal::dart::finish(context, result, out, watch::allblue_hid_watcher_close)
    }
}

#[no_mangle]
pub unsafe extern "C" fn allblue_hid_dart_discovery(
    capacity: usize,
    context: *mut c_void,
    out: *mut *mut allblue_hid_discover_watcher_t,
) -> i32 {
    // SAFETY: the caller supplies the output slot and transfers ownership to the port.
    unsafe {
        let result = discovery::allblue_hid_discover_watcher_open(
            capacity,
            Some(allblue_hid_dart_bell),
            context,
            out,
        );
        allblue_pal::dart::finish(
            context,
            result,
            out,
            discovery::allblue_hid_discover_watcher_close,
        )
    }
}
