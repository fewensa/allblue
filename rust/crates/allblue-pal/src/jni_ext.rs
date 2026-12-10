//! JNI thread attachment and process-lifetime bridge method registration.
mod values;

use crate::PalError;
pub use jni_sys as sys;
use std::{ffi::CStr, ptr, sync::OnceLock};
use sys::{jclass, jmethodID, jvalue, JNIEnv, JavaVM};
pub use values::{Env, Reply, Return};

type Result<T> = std::result::Result<T, PalError>;
pub type Descriptor = (&'static CStr, &'static CStr);

struct Registered {
    vm: *mut JavaVM,
    class: jclass,
    methods: Vec<jmethodID>,
}

// SAFETY: JavaVM and global class references may cross threads. Method IDs
// are immutable and remain valid while the global reference holds the class.
unsafe impl Send for Registered {}
// SAFETY: Each caller obtains its own thread-local JNIEnv before using the IDs.
unsafe impl Sync for Registered {}

#[derive(Default)]
pub struct JavaVmSlot(OnceLock<Registered>);

impl JavaVmSlot {
    pub const fn new() -> Self {
        Self(OnceLock::new())
    }

    /// Cache the bridge while the loading class loader is active.
    pub fn install(&'static self, env: &Env, name: &CStr, methods: &[Descriptor]) -> Result<()> {
        let vm = env.vm()?;
        if let Some(current) = self.0.get() {
            return if current.vm == vm {
                Ok(())
            } else {
                Err(PalError::new("Different Java VM"))
            };
        }
        let raw_env = env;
        let env = env.0;
        // SAFETY: The caller supplies the current thread environment. The local
        // class is valid until deleted, then the global reference pins all IDs.
        unsafe {
            let f = &(**env).v1_2;
            let local = (f.FindClass)(env, name.as_ptr());
            Env::check(env)?;
            if local.is_null() {
                return Err(PalError::new("Find bridge class"));
            }
            let class = (f.NewGlobalRef)(env, local);
            (f.DeleteLocalRef)(env, local);
            Env::check(env)?;
            if class.is_null() {
                return Err(PalError::new("Retain bridge class"));
            }
            let mut ids = Vec::with_capacity(methods.len());
            for (method, desc) in methods {
                let id = (f.GetStaticMethodID)(env, class, method.as_ptr(), desc.as_ptr());
                if Env::check(env).is_err() || id.is_null() {
                    (f.DeleteGlobalRef)(env, class);
                    return Err(PalError::new("Find static bridge method"));
                }
                ids.push(id);
            }
            if self
                .0
                .set(Registered {
                    vm,
                    class,
                    methods: ids,
                })
                .is_err()
            {
                (f.DeleteGlobalRef)(env, class);
                return self.install(raw_env, name, methods);
            }
        }
        Ok(())
    }

    #[cfg(any(
        target_os = "android",
        all(
            test,
            all(target_os = "linux", not(target_env = "ohos")),
            feature = "jni"
        )
    ))]
    pub(crate) fn is_registered(&self) -> bool {
        self.0.get().is_some()
    }

    pub fn attach(&self) -> Result<AttachGuard<'_>> {
        let registered = self
            .0
            .get()
            .ok_or(PalError::new("Java VM is not registered"))?;
        let vm = registered.vm;
        let mut raw = ptr::null_mut();
        // SAFETY: Registration pins this VM for the process. GetEnv determines
        // whether this guard owns attachment. The local frame bounds all locals
        // even when an already attached Java thread repeatedly calls Rust.
        unsafe {
            let f = &(**vm).v1_2;
            let status = (f.GetEnv)(vm, &mut raw, sys::JNI_VERSION_1_6);
            let detach = status == sys::JNI_EDETACHED;
            if (detach && (f.AttachCurrentThread)(vm, &mut raw, ptr::null_mut()) != sys::JNI_OK)
                || (!detach && status != sys::JNI_OK)
            {
                return Err(PalError::new("Attach native thread"));
            }
            let env = raw.cast::<JNIEnv>();
            if ((**env).v1_2.PushLocalFrame)(env, 16) != sys::JNI_OK {
                let _ = Env::check(env);
                if detach {
                    (f.DetachCurrentThread)(vm);
                }
                return Err(PalError::new("Create JNI local frame"));
            }
            Ok(AttachGuard {
                env: Env(env),
                registered,
                detach,
            })
        }
    }
}

pub struct AttachGuard<'a> {
    env: Env,
    registered: &'a Registered,
    detach: bool,
}

impl AttachGuard<'_> {
    pub fn string_arg(&self, value: &str) -> Result<jvalue> {
        self.env.string_arg(value)
    }
    pub fn bytes_arg(&self, value: &[u8]) -> Result<jvalue> {
        self.env.bytes_arg(value)
    }

    /// # Safety
    /// Index, arguments (including local reference lifetimes), and result kind
    /// must match the installed static method descriptor.
    pub unsafe fn invoke(&self, index: usize, args: &[jvalue], kind: Return) -> Result<Reply> {
        let env = self.env.0;
        let class = self.registered.class;
        let method = self.registered.methods[index];
        // SAFETY: The registered class pins the ID. The caller guarantees its
        // descriptor matches this call. Copy Java objects before popping our frame.
        unsafe {
            let f = &(**env).v1_2;
            let args = args.as_ptr();
            match kind {
                Return::Void => {
                    (f.CallStaticVoidMethodA)(env, class, method, args);
                    Env::check(env)?;
                    Ok(Reply::Void)
                }
                Return::Int => {
                    let n = (f.CallStaticIntMethodA)(env, class, method, args);
                    Env::check(env)?;
                    Ok(Reply::Int(n))
                }
                Return::String | Return::Strings => {
                    let obj = (f.CallStaticObjectMethodA)(env, class, method, args);
                    Env::check(env)?;
                    if matches!(kind, Return::String) {
                        self.env.string(obj).map(Reply::String)
                    } else {
                        self.env.strings(obj).map(Reply::Strings)
                    }
                }
            }
        }
    }
}

impl Drop for AttachGuard<'_> {
    fn drop(&mut self) {
        let vm = self.registered.vm;
        let env = self.env.0;
        // SAFETY: attach pushed exactly one frame on this thread. Detach
        // only if this guard performed the matching attach.
        unsafe {
            ((**env).v1_2.PopLocalFrame)(env, ptr::null_mut());
            if self.detach {
                ((**vm).v1_2.DetachCurrentThread)(vm);
            }
        }
    }
}
