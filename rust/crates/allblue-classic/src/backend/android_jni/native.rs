use super::state::{
    build_found_device, decode_bonded_devices, decode_error_code, parse_bridge_error,
    scan_registry, session_registry,
};
use crate::ClassicDevice;
use allblue_core::{Error, ErrorCode, Result};
use allblue_pal::{
    jni_ext::{sys::*, Descriptor, Env, JavaVmSlot, Reply, Return},
    PalError,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

static PAIR_VM: JavaVmSlot = JavaVmSlot::new();
static JAVA_VM: JavaVmSlot = JavaVmSlot::new();

#[repr(usize)]
enum Method {
    GetBondedDevices,
    StartDiscovery,
    StopDiscovery,
    Connect,
    Write,
    CloseConnection,
}

const METHODS: &[Descriptor] = &[
    (c"getBondedDevices", c"()[Ljava/lang/String;"),
    (c"startDiscovery", c"(J)Ljava/lang/String;"),
    (c"stopDiscovery", c"(J)V"),
    (
        c"connect",
        c"(JLjava/lang/String;Ljava/lang/String;ZJ)Ljava/lang/String;",
    ),
    (c"write", c"(J[B)I"),
    (c"closeConnection", c"(J)V"),
];

pub fn register_java_vm(env: &Env) -> Result<()> {
    // Older hosts can still use their discovery/RFCOMM bridge when this optional method is missing.
    let _ = PAIR_VM.install(
        env,
        c"io/allblue/android/ALLBlueClassicBridge",
        &[(c"preparePairing", c"(Ljava/lang/String;ZJ)I")],
    );
    JAVA_VM
        .install(env, c"io/allblue/android/ALLBlueClassicBridge", METHODS)
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

pub(crate) fn prepare_pairing(
    id: Option<&str>,
    interactive: bool,
    timeout: std::time::Duration,
) -> Result<allblue_core::AccessStatus> {
    use allblue_core::AccessStatus as S;
    let address = id
        .map(super::state::canonical_android_address)
        .transpose()?
        .unwrap_or_default();
    let env = PAIR_VM
        .attach()
        .map_err(|e| Error::new(ErrorCode::Unsupported, e.to_string()))?;
    let args = [
        env.string_arg(&address).map_err(io)?,
        jvalue { z: interactive },
        jvalue {
            j: i64::try_from(timeout.as_millis()).unwrap_or(i64::MAX),
        },
    ];
    // SAFETY: preparePairing is registered with (Ljava/lang/String;ZJ)I.
    let reply = unsafe { env.invoke(0, &args, Return::Int) }.map_err(io)?;
    Ok(match reply {
        Reply::Int(0) => S::Ready,
        Reply::Int(1) => S::PermissionNeeded,
        Reply::Int(3) => S::PairingNeeded,
        Reply::Int(4) => S::PoweredOff,
        Reply::Int(5) => S::Denied,
        Reply::Int(6) => S::Unsupported,
        Reply::Int(8) => S::Unknown,
        Reply::Int(9) => S::Cancelled,
        Reply::Int(10) => S::Timeout,
        Reply::Int(12) => S::Unavailable,
        Reply::Int(-8) => {
            return Err(Error::new(
                ErrorCode::Busy,
                "Run Android bonding off the main thread",
            ))
        }
        Reply::Int(-1) => {
            return Err(Error::new(
                ErrorCode::InvalidArg,
                "Invalid Android pairing target",
            ))
        }
        _ => return Err(Error::new(ErrorCode::Io, "Invalid Android bond result")),
    })
}

fn io(error: PalError) -> Error {
    Error::new(ErrorCode::Io, error.context)
}

fn bridge_status(reply: Reply) -> Result<()> {
    match reply {
        Reply::String(text) if text.is_empty() => Ok(()),
        Reply::String(text) => Err(parse_bridge_error(&text)),
        _ => Err(Error::new(ErrorCode::Internal, "Invalid bridge result")),
    }
}

pub(crate) fn get_bonded_devices() -> Result<Vec<ClassicDevice>> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [];
    // SAFETY: getBondedDevices is registered with descriptor ()[Ljava/lang/String;.
    let reply = unsafe { env.invoke(Method::GetBondedDevices as usize, &args, Return::Strings) }
        .map_err(io)?;
    let Reply::Strings(entries) = reply else {
        return Err(Error::new(ErrorCode::Internal, "Invalid bridge result"));
    };
    decode_bonded_devices(&entries)
}

pub(crate) fn start_discovery(handle: u64) -> Result<()> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [jvalue { j: handle as jlong }];
    // SAFETY: startDiscovery is registered with descriptor (J)Ljava/lang/String;.
    let reply = unsafe { env.invoke(Method::StartDiscovery as usize, &args, Return::String) }
        .map_err(io)?;
    bridge_status(reply)
}

pub(crate) fn stop_discovery(handle: u64) {
    let Ok(env) = JAVA_VM.attach() else { return };
    let args = [jvalue { j: handle as jlong }];
    // SAFETY: stopDiscovery is registered with descriptor (J)V.
    let _ = unsafe { env.invoke(Method::StopDiscovery as usize, &args, Return::Void) };
}

pub(crate) fn connect(
    handle: u64,
    address: &str,
    spp_uuid: &str,
    secure: bool,
    timeout_ms: i64,
) -> Result<()> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [
        jvalue { j: handle as jlong },
        env.string_arg(address).map_err(io)?,
        env.string_arg(spp_uuid).map_err(io)?,
        jvalue { z: secure },
        jvalue { j: timeout_ms },
    ];
    // SAFETY: connect is registered with descriptor (JLjava/lang/String;Ljava/lang/String;ZJ)Ljava/lang/String;.
    let reply =
        unsafe { env.invoke(Method::Connect as usize, &args, Return::String) }.map_err(io)?;
    bridge_status(reply)
}

pub(crate) fn write(handle: u64, bytes: &[u8]) -> Result<usize> {
    let env = JAVA_VM.attach().map_err(io)?;
    let args = [
        jvalue { j: handle as jlong },
        env.bytes_arg(bytes).map_err(io)?,
    ];
    // SAFETY: write is registered with descriptor (J[B)I.
    let reply = unsafe { env.invoke(Method::Write as usize, &args, Return::Int) }.map_err(io)?;
    let Reply::Int(written) = reply else {
        return Err(Error::new(ErrorCode::Internal, "Invalid bridge result"));
    };
    if written < 0 {
        return Err(Error::new(
            decode_error_code(written),
            format!("Android RFCOMM write failed (code {written})"),
        ));
    }
    Ok(written as usize)
}

pub(crate) fn close_connection(handle: u64) {
    let Ok(env) = JAVA_VM.attach() else { return };
    let args = [jvalue { j: handle as jlong }];
    // SAFETY: closeConnection is registered with descriptor (J)V.
    let _ = unsafe { env.invoke(Method::CloseConnection as usize, &args, Return::Void) };
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeInit(
    env: Env,
    _class: jclass,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| register_java_vm(&env)));
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeOnClassicDeviceFound(
    env: Env,
    _class: jclass,
    scan_handle: jlong,
    address: jstring,
    name: jstring,
    bonded: jboolean,
    has_rssi: jboolean,
    rssi: jint,
    uuids: jobjectArray,
) {
    // SAFETY: The registered callback descriptor supplies the declared Java reference types.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        let Some(state) = scan_registry().get(scan_handle as u64) else {
            return;
        };
        let addr = env.string(address).unwrap_or_default();
        if addr.is_empty() {
            return;
        }
        let dev_name = env.string(name).unwrap_or_default();
        let uuid_list = env.strings(uuids).unwrap_or_default();
        let rssi_opt =
            has_rssi.then_some(rssi.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16);
        let device = build_found_device(addr, dev_name, bonded, rssi_opt, uuid_list);
        state.on_found(device);
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeOnClassicDiscoveryFinished(
    env: Env,
    _class: jclass,
    _scan_handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| register_java_vm(&env)));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeOnClassicData(
    env: Env,
    _class: jclass,
    conn_handle: jlong,
    data: jbyteArray,
    length: jint,
) {
    // SAFETY: The registered callback descriptor supplies the declared Java reference types.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        let Some(state) = session_registry().get(conn_handle as u64) else {
            return;
        };
        if data.is_null() || length <= 0 {
            return;
        }
        if let Ok(bytes) = env.bytes(data, length) {
            if !bytes.is_empty() {
                state.push_data(&bytes);
            }
        }
    }));
}

#[no_mangle]
pub unsafe extern "system" fn Java_io_allblue_android_ALLBlueClassicBridge_nativeOnClassicDisconnected(
    env: Env,
    _class: jclass,
    conn_handle: jlong,
    error_code: jint,
    message: jstring,
) {
    // SAFETY: The registered callback descriptor supplies the declared Java reference types.
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if let Some(state) = session_registry().get(conn_handle as u64) {
            let msg = env.string(message).unwrap_or_default();
            state.on_disconnected(error_code, msg);
        }
    }));
}
