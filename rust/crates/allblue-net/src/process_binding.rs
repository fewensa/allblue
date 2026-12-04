use crate::NetworkBinding;
use allblue_core::{Error, ErrorCode, Result};

/// An explicit lease on the process default for newly opened sockets and name resolution.
pub struct ProcessNetworkBinding {
    #[cfg(target_os = "android")]
    token: Option<i32>,
    #[cfg(not(target_os = "android"))]
    _private: (),
}

impl ProcessNetworkBinding {
    /// Acquire a previously selected OS network. Ordinary channel opens never call this.
    pub fn acquire(selected: &NetworkBinding) -> Result<Self> {
        #[cfg(target_os = "android")]
        {
            let handle = selected
                .android_network_handle
                .filter(|&h| h != 0)
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::InvalidArg,
                        "A selected Android network handle is required",
                    )
                })?;
            Ok(Self {
                token: Some(android::acquire(handle)?),
            })
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = selected;
            Err(Error::new(
                ErrorCode::Unsupported,
                "No process-default network selector on this host",
            ))
        }
    }

    pub fn close(&mut self) -> Result<()> {
        #[cfg(target_os = "android")]
        if let Some(token) = self.token {
            android::release(token)?;
            self.token = None;
        }
        Ok(())
    }
}

impl Drop for ProcessNetworkBinding {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(target_os = "android")]
pub(crate) mod android {
    use super::*;
    use allblue_pal::jni_ext::{sys::jvalue, Env, JavaVmSlot, Reply, Return};
    static PROCESS: JavaVmSlot = JavaVmSlot::new();

    pub(crate) fn register(env: &Env) -> Result<()> {
        PROCESS
            .install(
                env,
                c"io/allblue/android/ProcessNetworkBinding",
                &[(c"acquireHandle", c"(J)I"), (c"releaseHandle", c"(I)I")],
            )
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))
    }

    fn result(reply: Reply) -> Result<i32> {
        let Reply::Int(n) = reply else {
            return Err(Error::new(
                ErrorCode::Internal,
                "Invalid process binding reply",
            ));
        };
        if n >= 0 {
            return Ok(n);
        }
        let code = match n {
            -1 => ErrorCode::InvalidArg,
            -3 => ErrorCode::Permission,
            -5 => ErrorCode::Disconnected,
            -7 => ErrorCode::Unsupported,
            -8 => ErrorCode::Busy,
            _ => ErrorCode::Io,
        };
        Err(Error::new(code, "Android process network selection failed"))
    }

    pub(super) fn acquire(handle: u64) -> Result<i32> {
        let env = PROCESS
            .attach()
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        // SAFETY: registered acquireHandle takes one Java long and returns an int.
        let reply = unsafe { env.invoke(0, &[jvalue { j: handle as i64 }], Return::Int) }
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        result(reply)
    }

    pub(super) fn release(token: i32) -> Result<()> {
        let env = PROCESS
            .attach()
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        // SAFETY: registered releaseHandle takes one Java int and returns an int.
        let reply = unsafe { env.invoke(1, &[jvalue { i: token }], Return::Int) }
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        result(reply).map(|_| ())
    }
}
