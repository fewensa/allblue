//! Rust cdylibs hide symbols originating in static C archives. Export explicit
//! forwarders so Dart can resolve the shims directly from liballblue.so.
use std::ffi::{c_char, c_void};

macro_rules! port {
    ($name:ident => $implementation:ident($($param:ident: $ty:ty),*)) => {
        extern "C" {
            fn $implementation($($param: $ty),*);
        }

        #[no_mangle]
        pub unsafe extern "C" fn $name($($param: $ty),*) {
            // SAFETY: this entry point has the ownership and lifetime contract
            // of the C callback it forwards to.
            unsafe { $implementation($($param),*) };
        }
    };
}

port!(allblue_dart_post_packet => allblue_dart_impl_post_packet(detail: *const c_void, context: *mut c_void));
port!(allblue_dart_post_submitted => allblue_dart_impl_post_submitted(context: *mut c_void));
port!(allblue_dart_post_net => allblue_dart_impl_post_net(detail: *const c_void, context: *mut c_void));
port!(allblue_dart_complete_net => allblue_dart_impl_complete_net(status: i32, diagnostic: *const c_char, context: *mut c_void));
port!(allblue_dart_post_classic => allblue_dart_impl_post_classic(device: *const c_void, context: *mut c_void));
port!(allblue_dart_complete_classic => allblue_dart_impl_complete_classic(context: *mut c_void));
