use super::*;
use crate::jni_ext::sys::{jint, JavaVM, JavaVMInitArgs, JavaVMOption, JNI_OK, JNI_VERSION_1_6};
use std::ffi::{c_void, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::Command;

#[test]
#[ignore = "requires a JDK and JAVA_HOME"]
fn lan_dispatch_uses_network_slot() -> Result<(), Box<dyn std::error::Error>> {
    let java = PathBuf::from(std::env::var_os("JAVA_HOME").ok_or("JAVA_HOME is required")?);
    let output = std::env::temp_dir().join(format!("allblue-lan-jni-{}", std::process::id()));
    std::fs::create_dir(&output)?;
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ALLBlueBluetoothAccess.java");
    assert!(Command::new(java.join("bin/javac"))
        .arg("-d")
        .arg(&output)
        .arg(fixture)
        .status()?
        .success());

    let library = CString::new(java.join("lib/server/libjvm.so").as_os_str().as_bytes())?;
    // SAFETY: the terminated path points to the fixture's JDK. Keep it loaded for
    // this process because the registered JNI slots retain VM references.
    let jvm = unsafe { libc::dlopen(library.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    assert!(!jvm.is_null(), "Could not load the JVM");
    // SAFETY: the live JDK library exports JNI_CreateJavaVM with the JNI signature.
    let symbol = unsafe { libc::dlsym(jvm, c"JNI_CreateJavaVM".as_ptr()) };
    assert!(!symbol.is_null(), "Missing JNI_CreateJavaVM");
    type Create =
        unsafe extern "system" fn(*mut *mut JavaVM, *mut *mut c_void, *mut c_void) -> jint;
    // SAFETY: the symbol is the checked JNI entrypoint with that exact signature.
    let create = unsafe { std::mem::transmute::<*mut c_void, Create>(symbol) };
    let class_path = CString::new(format!("-Djava.class.path={}", output.display()))?;
    let mut options = [
        JavaVMOption {
            optionString: class_path.as_ptr().cast_mut(),
            extraInfo: std::ptr::null_mut(),
        },
        JavaVMOption {
            optionString: c"-Xcheck:jni".as_ptr().cast_mut(),
            extraInfo: std::ptr::null_mut(),
        },
    ];
    let mut init = JavaVMInitArgs {
        version: JNI_VERSION_1_6,
        nOptions: options.len() as jint,
        options: options.as_mut_ptr(),
        ignoreUnrecognized: false,
    };
    let mut vm = std::ptr::null_mut();
    let mut raw = std::ptr::null_mut();
    // SAFETY: init and options are live, and vm and raw are writable output pointers.
    let created = unsafe { create(&mut vm, &mut raw, std::ptr::from_mut(&mut init).cast()) };
    assert_eq!(created, JNI_OK);
    // SAFETY: a successful creation returned this thread's environment.
    let env = unsafe { Env::from_raw(raw.cast()) };
    register_local_network(&env)?;
    assert!(!permits_lan("192.168.10.8", Some(0x123_456_789))?);
    assert!(permits_lan("8.8.8.8", Some(0x123_456_789))?);
    std::fs::remove_dir_all(output)?;
    Ok(())
}
