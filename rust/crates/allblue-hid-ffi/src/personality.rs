//! Standalone fallback object for Apple static archives with unresolved compact-unwind records.
#![no_std]

#[cfg(target_vendor = "apple")]
#[no_mangle]
extern "C" fn rust_eh_personality() {}
