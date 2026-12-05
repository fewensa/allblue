#[cfg(any(feature = "ble", feature = "classic"))]
mod methods;
use crate::boundary::{guard, invalid};
use allblue_pal::jni_ext::sys::{jint, JavaVM, JNI_ERR, JNI_VERSION_1_6};
use std::ffi::c_void;

/// cbindgen:ignore
#[no_mangle]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut JavaVM, _reserved: *mut c_void) -> jint {
    guard(JNI_ERR, || {
        if vm.is_null() {
            return Err(invalid("Missing Java VM"));
        }
        #[cfg(any(
            feature = "ble",
            feature = "classic",
            feature = "net",
            feature = "usb",
            feature = "serial"
        ))]
        let env = {
            let mut raw = std::ptr::null_mut();
            // SAFETY: The VM owns this calling thread during JNI_OnLoad.
            let rc = unsafe { ((**vm).v1_2.GetEnv)(vm, &mut raw, JNI_VERSION_1_6) };
            if rc != 0 || raw.is_null() {
                return Err(invalid("Missing JNI environment"));
            }
            // SAFETY: GetEnv succeeded and the wrapper stays within this call.
            unsafe { allblue_pal::jni_ext::Env::from_raw(raw.cast()) }
        };
        #[cfg(any(feature = "ble", feature = "classic"))]
        allblue_pal::android_access::register(&env)
            .map_err(|_| invalid("Could not register Android access host"))?;
        #[cfg(feature = "ble")]
        {
            allblue_ble::backend::android_jni::register_java_vm(&env)?;
            methods::ble(&env).map_err(|_| invalid("Could not register BLE native methods"))?;
        }
        #[cfg(feature = "classic")]
        {
            allblue_classic::backend::android_jni::register_java_vm(&env)?;
            methods::classic(&env)
                .map_err(|_| invalid("Could not register Classic native methods"))?;
        }
        #[cfg(feature = "usb")]
        allblue_usb::backend::android_host::register(&env)?;
        #[cfg(all(feature = "serial", not(feature = "usb")))]
        allblue_serial::backend::android_usb_serial::register_host(&env)?;
        #[cfg(feature = "net")]
        {
            allblue_net::hotspot::android::register(&env)?;
            // Older Android hosts keep their transport access behavior.
            let _ = allblue_pal::android_access::register_local_network(&env);
        }
        Ok(JNI_VERSION_1_6)
    })
}
