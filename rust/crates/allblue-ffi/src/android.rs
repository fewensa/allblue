#[cfg(any(feature = "ble", feature = "classic"))]
mod methods;
use crate::boundary::{guard, invalid};
use jni::sys::{jint, JavaVM, JNI_ERR, JNI_VERSION_1_6};
use std::ffi::c_void;

/// cbindgen:ignore
#[no_mangle]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut JavaVM, _reserved: *mut c_void) -> jint {
    guard(JNI_ERR, || {
        if vm.is_null() {
            return Err(invalid("Missing Java VM"));
        }
        #[cfg(any(feature = "ble", feature = "classic"))]
        let machine = || {
            // SAFETY: Android passes the process JavaVM to JNI_OnLoad. These handles borrow that VM.
            unsafe { jni::JavaVM::from_raw(vm) }.map_err(|_| invalid("Invalid Java VM"))
        };
        #[cfg(any(feature = "ble", feature = "classic"))]
        let current = machine()?;
        #[cfg(any(feature = "ble", feature = "classic"))]
        let mut env = current
            .get_env()
            .map_err(|_| invalid("Missing JNI environment"))?;
        #[cfg(feature = "ble")]
        {
            allblue_ble::backend::android_jni::register_java_vm(machine()?)?;
            methods::ble(&mut env).map_err(|_| invalid("Could not register BLE native methods"))?;
        }
        #[cfg(feature = "classic")]
        {
            allblue_classic::backend::android_jni::register_java_vm(machine()?)?;
            methods::classic(&mut env)
                .map_err(|_| invalid("Could not register Classic native methods"))?;
        }
        Ok(JNI_VERSION_1_6)
    })
}
