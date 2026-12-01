use jni::{errors::Result, JNIEnv, NativeMethod};

// The transport crates provide the implementations. Register their addresses on load so
// Java can call them while the shared library exports only the public ABI and JNI_OnLoad.
macro_rules! method {
    ($prefix:literal, $name:ident, $sig:literal) => {{
        mod symbol {
            core::arch::global_asm!(concat!(".hidden ", $prefix, stringify!($name)));
            extern "system" {
                #[link_name = concat!($prefix, stringify!($name))]
                pub(super) static ADDRESS: u8;
            }
        }
        // Only take the symbol address. The JVM invokes the transport function
        // using the method descriptor, and Rust never reads its code as data.
        NativeMethod {
            name: stringify!($name).into(),
            sig: $sig.into(),
            fn_ptr: std::ptr::addr_of!(symbol::ADDRESS).cast_mut().cast(),
        }
    }};
}

#[cfg(feature = "ble")]
pub(super) fn ble(env: &mut JNIEnv<'_>) -> Result<()> {
    macro_rules! callback {
        ($name:ident, $sig:literal) => {
            method!("Java_io_allblue_android_ALLBlueBleBridge_", $name, $sig)
        };
    }
    env.register_native_methods(
        "io/allblue/android/ALLBlueBleBridge",
        &[
            callback!(nativeInit, "()V"),
            callback!(
                nativeOnBleScanResult,
                "(JLjava/lang/String;Ljava/lang/String;IZ[Ljava/lang/String;[I[[B)V"
            ),
            callback!(nativeOnBleScanFailed, "(JI)V"),
            callback!(
                nativeOnBleConnected,
                "(JI[Ljava/lang/String;[I[Ljava/lang/String;[I)V"
            ),
            callback!(nativeOnBleConnectFailed, "(JILjava/lang/String;)V"),
            callback!(nativeOnBleDisconnected, "(JI)V"),
            callback!(nativeOnBleMtuChanged, "(JI)V"),
            callback!(
                nativeOnBleSubscribeComplete,
                "(JLjava/lang/String;Ljava/lang/String;I)V"
            ),
            callback!(
                nativeOnBleNotification,
                "(JLjava/lang/String;Ljava/lang/String;[B)V"
            ),
            callback!(nativeOnBleWriteComplete, "(JI)V"),
            callback!(nativeOnBleWriteReady, "(J)V"),
            callback!(nativeOnBleRssiRead, "(JII)V"),
        ],
    )
}

#[cfg(feature = "classic")]
pub(super) fn classic(env: &mut JNIEnv<'_>) -> Result<()> {
    macro_rules! callback {
        ($name:ident, $sig:literal) => {
            method!("Java_io_allblue_android_ALLBlueClassicBridge_", $name, $sig)
        };
    }
    env.register_native_methods(
        "io/allblue/android/ALLBlueClassicBridge",
        &[
            callback!(nativeInit, "()V"),
            callback!(
                nativeOnClassicDeviceFound,
                "(JLjava/lang/String;Ljava/lang/String;ZZI[Ljava/lang/String;)V"
            ),
            callback!(nativeOnClassicDiscoveryFinished, "(J)V"),
            callback!(nativeOnClassicData, "(J[BI)V"),
            callback!(nativeOnClassicDisconnected, "(JILjava/lang/String;)V"),
        ],
    )
}
