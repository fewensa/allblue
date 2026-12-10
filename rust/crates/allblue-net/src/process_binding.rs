use crate::{NetworkBinding, WifiHotspotConfig};
use allblue_core::Result;
#[cfg(not(target_env = "ohos"))]
use allblue_core::{Error, ErrorCode};
#[cfg(target_os = "android")]
use std::sync::{Arc, Mutex};

/// An explicit lease on the process default for newly opened sockets and name resolution.
pub struct ProcessNetworkBinding {
    #[cfg(target_env = "ohos")]
    handle: allblue_pal::ohos::Handle,
    #[cfg(target_os = "android")]
    token: Arc<Mutex<Option<i32>>>,
    #[cfg(target_os = "android")]
    hotspot: Option<crate::HotspotLease>,
    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
    _private: (),
}

impl ProcessNetworkBinding {
    /// Acquire a previously selected OS network. Ordinary channel opens never call this.
    pub fn acquire(selected: &NetworkBinding) -> Result<Self> {
        #[cfg(target_env = "ohos")]
        {
            Ok(Self {
                handle: crate::hotspot::ohos::process_binding(selected)?,
            })
        }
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
            Ok(Self::from_token(android::acquire(handle)?))
        }
        #[cfg(not(any(target_os = "android", target_env = "ohos")))]
        {
            let _ = selected;
            Err(Self::unsupported())
        }
    }

    /// Share a confirmed Wi-Fi association and set it as the process default.
    /// A noninteractive call can reuse an existing matching association.
    pub fn acquire_wifi(config: WifiHotspotConfig, interactive: bool) -> Result<Self> {
        #[cfg(target_env = "ohos")]
        {
            let association = crate::hotspot::acquire(config, interactive)?;
            Self::acquire(&association.info().binding)
        }
        #[cfg(target_os = "android")]
        {
            let association = crate::hotspot::acquire(config, interactive)?;
            let info = association.info();
            let id = match info.binding.android_network_handle {
                Some(handle) => android::acquire(handle)?,
                None => android::acquire_borrowed(association.framework_session()?)?,
            };
            let mut lease = Self::from_token(id);
            let token = lease.token.clone();
            association.on_lost(move || {
                // On restoration failure the caller can still retry explicit close.
                let _ = Self::release(&token);
            })?;
            lease.hotspot = Some(association);
            Ok(lease)
        }
        #[cfg(not(any(target_os = "android", target_env = "ohos")))]
        {
            let _ = (config, interactive);
            Err(Self::unsupported())
        }
    }

    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
    fn unsupported() -> Error {
        Error::new(
            ErrorCode::Unsupported,
            "No process-default network selector on this host",
        )
    }

    #[cfg(target_os = "android")]
    fn from_token(id: i32) -> Self {
        Self {
            token: Arc::new(Mutex::new(Some(id))),
            hotspot: None,
        }
    }

    #[cfg(target_os = "android")]
    fn release(token: &Mutex<Option<i32>>) -> Result<()> {
        let mut token = token.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(id) = *token {
            android::release(id)?;
            *token = None;
        }
        Ok(())
    }

    pub fn close(&mut self) -> Result<()> {
        #[cfg(target_env = "ohos")]
        return self.handle.close().map_err(Into::into);
        #[cfg(target_os = "android")]
        {
            Self::release(&self.token)?;
            // Restore the process route before releasing the underlying association.
            self.hotspot.take();
        }
        #[cfg(not(target_env = "ohos"))]
        Ok(())
    }
}

impl Drop for ProcessNetworkBinding {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        if let Some(id) = self.token.lock().unwrap_or_else(|p| p.into_inner()).take() {
            android::abandon(id);
        }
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
                &[
                    (c"acquireHandle", c"(J)I"),
                    (c"releaseHandle", c"(I)I"),
                    (c"acquireBorrowed", c"(I)I"),
                    (c"abandonHandle", c"(I)V"),
                ],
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

    pub(super) fn acquire_borrowed(id: i32) -> Result<i32> {
        let env = PROCESS
            .attach()
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        // SAFETY: acquireBorrowed takes the ID of the still-owned hotspot session.
        let reply = unsafe { env.invoke(2, &[jvalue { i: id }], Return::Int) }
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        result(reply)
    }

    pub(super) fn abandon(token: i32) {
        if let Ok(env) = PROCESS.attach() {
            // SAFETY: registered abandonHandle takes an int token, with no return value.
            let _ = unsafe { env.invoke(3, &[jvalue { i: token }], Return::Void) };
        }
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
