// Compact unwind records in the Apple system crates still reference this in abort builds.
#[no_mangle]
extern "C" fn rust_eh_personality() {}
