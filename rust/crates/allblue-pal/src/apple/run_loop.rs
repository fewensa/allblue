//! A persistent signal source wakes the HID thread even if a command arrives before it sleeps.
use core_foundation::base::TCFType;
use core_foundation::runloop::*;
use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use std::sync::Arc;

pub(super) struct Signal {
    run_loop: CFRunLoop,
    source: CFRunLoopSource,
}
// SAFETY: this wrapper only signals the source from other threads; its context has no data.
unsafe impl Send for Signal {}
// SAFETY: CFRunLoopSourceSignal and CFRunLoopWakeUp support concurrent callers.
unsafe impl Sync for Signal {}

extern "C" fn perform(_: *const c_void) {}

impl Signal {
    pub fn new() -> io::Result<Arc<Self>> {
        let run_loop = CFRunLoop::get_current();
        let mut ctx = CFRunLoopSourceContext {
            version: 0,
            info: null_mut(),
            retain: None,
            release: None,
            copyDescription: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform,
        };
        // SAFETY: the framework copies this version-zero context with a static callback.
        let raw = unsafe { CFRunLoopSourceCreate(null(), 0, &mut ctx) };
        if raw.is_null() {
            return Err(io::Error::other("Could not create HID command source"));
        }
        // SAFETY: Create transfers a valid retained source. The mode is a system constant.
        let source = unsafe { CFRunLoopSource::wrap_under_create_rule(raw) };
        // SAFETY: this is the system default run-loop mode.
        run_loop.add_source(&source, unsafe { kCFRunLoopDefaultMode });
        Ok(Arc::new(Self { run_loop, source }))
    }
    pub fn wake(&self) {
        // SAFETY: both referenced objects remain live. A signal persists until serviced.
        unsafe {
            CFRunLoopSourceSignal(self.source.as_concrete_TypeRef());
            CFRunLoopWakeUp(self.run_loop.as_concrete_TypeRef());
        }
    }
    pub fn wait(&self) {
        // SAFETY: the owning thread runs this mode and returns after servicing one source.
        unsafe {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 3600.0, 1);
        }
    }
}
impl Drop for Signal {
    fn drop(&mut self) {
        // SAFETY: invalidation removes the source from its run loop while both remain retained.
        unsafe {
            CFRunLoopSourceInvalidate(self.source.as_concrete_TypeRef());
        }
    }
}
