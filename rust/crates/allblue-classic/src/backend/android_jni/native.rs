use super::state::{
    build_found_device, decode_bonded_devices, decode_error_code, parse_bridge_error,
    scan_registry, session_registry,
};
use crate::ClassicDevice;
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::jni_ext::JavaVmSlot;
use jni::{
    objects::{JByteArray, JClass, JObject, JObjectArray, JString, JValue},
    sys::{jboolean, jint, jlong},
    JNIEnv, JavaVM,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

const BRIDGE_CLASS: &str = "io/allblue/android/ALLBlueClassicBridge";

static JAVA_VM: JavaVmSlot = JavaVmSlot::new();

pub fn register_java_vm(vm: JavaVM) -> Result<()> {
    JAVA_VM
        .install(vm)
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

fn maybe_install_vm(env: &JNIEnv<'_>) {
    if let Ok(vm) = env.get_java_vm() {
        let _ = JAVA_VM.install(vm);
    }
}

fn jni_err(context: &str, err: jni::errors::Error) -> Error {
    Error::new(ErrorCode::Io, format!("{context}: {err}"))
}

fn check_jni_exception(env: &mut JNIEnv<'_>, context: &str) -> Result<()> {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return Err(Error::new(
            ErrorCode::Io,
            format!("{context}: Java exception raised"),
        ));
    }
    Ok(())
}

fn read_jstring(env: &mut JNIEnv<'_>, value: &JString<'_>) -> String {
    if value.is_null() {
        return String::new();
    }
    env.get_string(value)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn read_string_array(env: &mut JNIEnv<'_>, array: &JObjectArray<'_>) -> Result<Vec<String>> {
    if array.is_null() {
        return Ok(Vec::new());
    }
    let len = env
        .get_array_length(array)
        .map_err(|e| jni_err("get_array_length", e))?;
    let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    for i in 0..len {
        let obj = env
            .get_object_array_element(array, i)
            .map_err(|e| jni_err("get_object_array_element", e))?;
        if obj.is_null() {
            out.push(String::new());
        } else {
            out.push(read_jstring(env, &JString::from(obj)));
        }
    }
    Ok(out)
}

fn check_optional_error_string(env: &mut JNIEnv<'_>, obj: JObject<'_>) -> Result<()> {
    if obj.is_null() {
        return Ok(());
    }
    let text = read_jstring(env, &JString::from(obj));
    if text.is_empty() {
        Ok(())
    } else {
        Err(parse_bridge_error(&text))
    }
}

pub(crate) fn get_bonded_devices() -> Result<Vec<ClassicDevice>> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueClassicBridge", e))?;
    let raw = env
        .call_static_method(class, "getBondedDevices", "()[Ljava/lang/String;", &[])
        .map_err(|e| jni_err("ALLBlueClassicBridge.getBondedDevices", e))?;
    check_jni_exception(&mut env, "getBondedDevices")?;
    let obj = raw.l().map_err(|e| jni_err("unwrap getBondedDevices", e))?;
    let entries = read_string_array(&mut env, &JObjectArray::from(obj))?;
    decode_bonded_devices(&entries)
}

pub(crate) fn start_discovery(handle: u64) -> Result<()> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueClassicBridge", e))?;
    let raw = env
        .call_static_method(
            class,
            "startDiscovery",
            "(J)Ljava/lang/String;",
            &[JValue::Long(handle as jlong)],
        )
        .map_err(|e| jni_err("ALLBlueClassicBridge.startDiscovery", e))?;
    check_jni_exception(&mut env, "startDiscovery")?;
    let obj = raw.l().map_err(|e| jni_err("unwrap startDiscovery", e))?;
    check_optional_error_string(&mut env, obj)
}

pub(crate) fn stop_discovery(handle: u64) {
    let Ok(mut env) = JAVA_VM.attach() else {
        return;
    };
    let Ok(class) = env.find_class(BRIDGE_CLASS) else {
        return;
    };
    let _ = env.call_static_method(
        class,
        "stopDiscovery",
        "(J)V",
        &[JValue::Long(handle as jlong)],
    );
    let _ = env.exception_clear();
}

pub(crate) fn connect(
    handle: u64,
    address: &str,
    spp_uuid: &str,
    secure: bool,
    timeout_ms: i64,
) -> Result<()> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueClassicBridge", e))?;
    let jaddr = env
        .new_string(address)
        .map_err(|e| jni_err("new_string address", e))?;
    let juuid = env
        .new_string(spp_uuid)
        .map_err(|e| jni_err("new_string spp_uuid", e))?;
    let raw = env
        .call_static_method(
            class,
            "connect",
            "(JLjava/lang/String;Ljava/lang/String;ZJ)Ljava/lang/String;",
            &[
                JValue::Long(handle as jlong),
                JValue::Object(&jaddr),
                JValue::Object(&juuid),
                JValue::Bool(u8::from(secure)),
                JValue::Long(timeout_ms as jlong),
            ],
        )
        .map_err(|e| jni_err("ALLBlueClassicBridge.connect", e))?;
    check_jni_exception(&mut env, "connect")?;
    let obj = raw.l().map_err(|e| jni_err("unwrap connect", e))?;
    check_optional_error_string(&mut env, obj)
}

pub(crate) fn write(handle: u64, bytes: &[u8]) -> Result<usize> {
    let mut env = JAVA_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let class = env
        .find_class(BRIDGE_CLASS)
        .map_err(|e| jni_err("find ALLBlueClassicBridge", e))?;
    let jdata = env
        .byte_array_from_slice(bytes)
        .map_err(|e| jni_err("byte_array_from_slice", e))?;
    let raw = env
        .call_static_method(
            class,
            "write",
            "(J[B)I",
            &[JValue::Long(handle as jlong), JValue::Object(&jdata)],
        )
        .map_err(|e| jni_err("ALLBlueClassicBridge.write", e))?;
    check_jni_exception(&mut env, "write")?;
    let written = raw.i().map_err(|e| jni_err("unwrap write", e))?;
    if written < 0 {
        return Err(Error::new(
            decode_error_code(written),
            format!("Android RFCOMM write failed (code {written})"),
        ));
    }
    Ok(written as usize)
}

pub(crate) fn close_connection(handle: u64) {
    let Ok(mut env) = JAVA_VM.attach() else {
        return;
    };
    let Ok(class) = env.find_class(BRIDGE_CLASS) else {
        return;
    };
    let _ = env.call_static_method(
        class,
        "closeConnection",
        "(J)V",
        &[JValue::Long(handle as jlong)],
    );
    let _ = env.exception_clear();
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeInit<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| maybe_install_vm(&env)));
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeOnClassicDeviceFound<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    scan_handle: jlong,
    address: JString<'local>,
    name: JString<'local>,
    bonded: jboolean,
    has_rssi: jboolean,
    rssi: jint,
    uuids: JObjectArray<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        let Some(state) = scan_registry().get(scan_handle as u64) else {
            return;
        };
        let addr = read_jstring(&mut env, &address);
        if addr.is_empty() {
            return;
        }
        let dev_name = read_jstring(&mut env, &name);
        let uuid_list = read_string_array(&mut env, &uuids).unwrap_or_default();
        let rssi_opt =
            (has_rssi != 0).then_some(rssi.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16);
        let device = build_found_device(addr, dev_name, bonded != 0, rssi_opt, uuid_list);
        state.on_found(device);
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeOnClassicDiscoveryFinished<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    _scan_handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| maybe_install_vm(&env)));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeOnClassicData<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    data: JByteArray<'local>,
    length: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        let Some(state) = session_registry().get(conn_handle as u64) else {
            return;
        };
        if data.is_null() || length <= 0 {
            return;
        }
        let Ok(array_len) = env.get_array_length(&data) else {
            return;
        };
        let clamped = usize::try_from(length.min(array_len)).unwrap_or(0);
        if clamped == 0 {
            return;
        }
        let mut raw = vec![0i8; clamped];
        if env.get_byte_array_region(&data, 0, &mut raw).is_ok() {
            let bytes: Vec<u8> = raw.into_iter().map(|b| b as u8).collect();
            state.push_data(&bytes);
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeOnClassicDisconnected<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    conn_handle: jlong,
    error_code: jint,
    message: JString<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        maybe_install_vm(&env);
        if let Some(state) = session_registry().get(conn_handle as u64) {
            let msg = read_jstring(&mut env, &message);
            state.on_disconnected(error_code, msg);
        }
    }));
}
