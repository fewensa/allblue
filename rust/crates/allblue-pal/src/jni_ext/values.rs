use super::{sys::*, PalError, Result};

pub enum Return {
    Void,
    Int,
    String,
    Strings,
}
pub enum Reply {
    Void,
    Int(i32),
    String(String),
    Strings(Vec<String>),
}

/// Thread-local JNI environment supplied by the VM or an attachment guard.
#[repr(transparent)]
pub struct Env(pub(super) *mut JNIEnv);

impl Env {
    /// # Safety
    /// The caller must keep the VM environment live on this thread through the
    /// last use of the wrapper.
    pub unsafe fn from_raw(raw: *mut JNIEnv) -> Self {
        Self(raw)
    }

    pub(super) fn vm(&self) -> Result<*mut JavaVM> {
        let mut vm = std::ptr::null_mut();
        // SAFETY: The environment is valid and vm is a writable out parameter.
        if unsafe { ((**self.0).v1_2.GetJavaVM)(self.0, &mut vm) } != JNI_OK {
            return Err(PalError::new("Get Java VM"));
        }
        Ok(vm)
    }

    /// # Safety
    /// Method pointers and descriptors must match the native methods of class.
    pub unsafe fn register(
        &self,
        name: &std::ffi::CStr,
        methods: &[JNINativeMethod],
    ) -> Result<()> {
        let n = count(methods.len())?;
        // SAFETY: The caller supplies matching native signatures. The local
        // class and the method array are valid for RegisterNatives.
        unsafe {
            let f = &(**self.0).v1_2;
            let class = (f.FindClass)(self.0, name.as_ptr());
            Self::check(self.0)?;
            if class.is_null() {
                return Err(PalError::new("Find bridge class"));
            }
            let status = (f.RegisterNatives)(self.0, class, methods.as_ptr(), n);
            (f.DeleteLocalRef)(self.0, class);
            Self::check(self.0)?;
            if status != JNI_OK {
                return Err(PalError::new("Register bridge callbacks"));
            }
        }
        Ok(())
    }

    /// # Safety
    /// The environment must be live on the calling thread.
    pub unsafe fn check(env: *mut JNIEnv) -> Result<()> {
        // SAFETY: Caller guarantees this is the current JNI environment.
        unsafe {
            let f = &(**env).v1_2;
            if (f.ExceptionCheck)(env) {
                (f.ExceptionClear)(env);
                return Err(PalError::new("Java exception raised"));
            }
        }
        Ok(())
    }

    pub(super) fn string_arg(&self, value: &str) -> Result<jvalue> {
        let utf16: Vec<_> = value.encode_utf16().collect();
        let n = count(utf16.len())?;
        // SAFETY: NewString copies n initialized UTF-16 code units.
        unsafe {
            let l = ((**self.0).v1_2.NewString)(self.0, utf16.as_ptr(), n);
            Self::check(self.0)?;
            Ok(jvalue { l })
        }
    }

    pub(super) fn bytes_arg(&self, value: &[u8]) -> Result<jvalue> {
        let n = count(value.len())?;
        // SAFETY: Allocate n bytes before copying exactly n from the slice.
        unsafe {
            let f = &(**self.0).v1_2;
            let l = (f.NewByteArray)(self.0, n);
            Self::check(self.0)?;
            (f.SetByteArrayRegion)(self.0, l, 0, n, value.as_ptr().cast());
            Self::check(self.0)?;
            Ok(jvalue { l })
        }
    }

    /// # Safety
    /// The argument must be a live Java string from this VM, or null.
    pub unsafe fn string(&self, value: jstring) -> Result<String> {
        if value.is_null() {
            return Ok(String::new());
        }
        // SAFETY: Read exactly the number of UTF-16 units reported by the VM.
        unsafe {
            let f = &(**self.0).v1_2;
            let n = (f.GetStringLength)(self.0, value);
            let mut units = vec![0; n as usize];
            (f.GetStringRegion)(self.0, value, 0, n, units.as_mut_ptr());
            Self::check(self.0)?;
            Ok(String::from_utf16_lossy(&units))
        }
    }

    /// # Safety
    /// The argument must be a live Java int array from this VM, or null.
    pub unsafe fn ints(&self, value: jintArray) -> Result<Vec<i32>> {
        if value.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: The destination holds exactly the reported array length.
        unsafe {
            let f = &(**self.0).v1_2;
            let n = (f.GetArrayLength)(self.0, value);
            let mut data = vec![0; n as usize];
            (f.GetIntArrayRegion)(self.0, value, 0, n, data.as_mut_ptr());
            Self::check(self.0)?;
            Ok(data)
        }
    }

    /// # Safety
    /// The argument must be a live Java byte array from this VM, or null.
    pub unsafe fn bytes(&self, value: jbyteArray, limit: i32) -> Result<Vec<u8>> {
        if value.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: Clamp the requested count to the actual array and buffer.
        unsafe {
            let f = &(**self.0).v1_2;
            let n = (f.GetArrayLength)(self.0, value).min(limit.max(0));
            let mut data = vec![0; n as usize];
            (f.GetByteArrayRegion)(self.0, value, 0, n, data.as_mut_ptr().cast());
            Self::check(self.0)?;
            Ok(data)
        }
    }

    unsafe fn elements<T>(
        &self,
        array: jobjectArray,
        mut copy: impl FnMut(jobject) -> Result<T>,
    ) -> Result<Vec<T>> {
        if array.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: Callers specify the element type via the bridge descriptor.
        // Release each temporary reference before processing the next element.
        unsafe {
            let f = &(**self.0).v1_2;
            let n = (f.GetArrayLength)(self.0, array);
            let mut out = Vec::with_capacity(n as usize);
            for i in 0..n {
                let local = (f.GetObjectArrayElement)(self.0, array, i);
                Self::check(self.0)?;
                let item = copy(local);
                (f.DeleteLocalRef)(self.0, local);
                out.push(item?);
            }
            Ok(out)
        }
    }

    /// # Safety
    /// The argument must be a live Java String[] from this VM, or null.
    pub unsafe fn strings(&self, array: jobjectArray) -> Result<Vec<String>> {
        // SAFETY: The caller guarantees each array element is a string.
        unsafe { self.elements(array, |s| self.string(s)) }
    }

    /// # Safety
    /// The argument must be a live Java byte[][] from this VM, or null.
    pub unsafe fn packets(&self, array: jobjectArray) -> Result<Vec<Option<Vec<u8>>>> {
        // SAFETY: The caller guarantees each non-null element is a byte array.
        unsafe {
            self.elements(array, |a| {
                (!a.is_null()).then(|| self.bytes(a, i32::MAX)).transpose()
            })
        }
    }
}

fn count(value: usize) -> Result<i32> {
    value
        .try_into()
        .map_err(|_| PalError::new("JNI array too large"))
}
