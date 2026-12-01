//! Scoped ownership for Objective-C objects used by native callbacks.
pub use objc2::rc::Retained as RetainedObjcPtr;
use objc2::rc::{autoreleasepool, AutoreleasePool, AutoreleaseSafe};

pub struct AutoreleaseScope;

impl AutoreleaseScope {
    /// Drain temporary objects on the calling thread when the callback returns.
    pub fn run<T>(
        callback: impl for<'pool> FnOnce(AutoreleasePool<'pool>) -> T + AutoreleaseSafe,
    ) -> T {
        autoreleasepool(callback)
    }
}
