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

#[cfg(feature = "objc2-core-bluetooth")]
pub enum BluetoothAuthorization {
    Legacy,
    Undetermined,
    Restricted,
    Allowed,
    Other,
}

/// This class query never creates a central manager or requests authorization.
#[cfg(feature = "objc2-core-bluetooth")]
pub fn bluetooth_authorization() -> BluetoothAuthorization {
    use objc2_core_bluetooth::{CBManager, CBManagerAuthorization as A};
    use BluetoothAuthorization::*;
    if !objc2::available!(macos = 10.15, ios = 13.1, tvos = 13.1, watchos = 6.1) {
        return Legacy;
    }
    // SAFETY: the OS availability check covers the CBManager class method.
    match unsafe { CBManager::authorization_class() } {
        A::AllowedAlways => Allowed,
        A::NotDetermined => Undetermined,
        A::Denied | A::Restricted => Restricted,
        _ => Other,
    }
}
