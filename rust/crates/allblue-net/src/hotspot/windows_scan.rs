use super::*;
use std::ffi::c_void;
use std::sync::{Condvar, Mutex};

struct Scan {
    interface: GUID,
    result: Mutex<Option<Result<()>>>,
    changed: Condvar,
}

// The handle closes before the context is freed, including on early returns.
struct Registration {
    client: Client,
    scan: Box<Scan>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: the handle and callback context are still live. Unregistration drains callbacks.
        unsafe {
            WlanRegisterNotification(
                self.client.0,
                WLAN_NOTIFICATION_SOURCE_NONE,
                0,
                None,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
            );
        }
    }
}

unsafe extern "system" fn notify(data: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    // SAFETY: WLAN lends the notification for this call and Registration owns the context.
    let (data, scan) = unsafe { (&*data, &*context.cast::<Scan>()) };
    let a = &data.InterfaceGuid;
    let b = &scan.interface;
    if data.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM
        || (a.data1, a.data2, a.data3, a.data4) != (b.data1, b.data2, b.data3, b.data4)
    {
        return;
    }
    let result = if data.NotificationCode == wlan_notification_acm_scan_complete as u32 {
        Ok(())
    } else if data.NotificationCode == wlan_notification_acm_scan_fail as u32 {
        let mut error = Error::new(ErrorCode::Io, "Wi-Fi scan failed");
        if data.dwDataSize >= 4 && !data.pData.is_null() {
            // SAFETY: scan-fail includes a DWORD reason in the checked callback payload.
            error = error.with_os_error(unsafe { data.pData.cast::<i32>().read_unaligned() });
        }
        Err(error)
    } else {
        return;
    };
    scan.result
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert(result);
    scan.changed.notify_one();
}

pub(super) fn wait(
    interface: &GUID,
    start: Instant,
    timeout: Duration,
    cancel: Option<&WifiJoinCancellation>,
) -> Result<()> {
    let registration = Registration {
        client: client()?,
        scan: Box::new(Scan {
            interface: *interface,
            result: Mutex::new(None),
            changed: Condvar::new(),
        }),
    };
    let scan = &*registration.scan;
    let remaining = || {
        if let Some(token) = cancel {
            token.check()?;
        }
        timeout
            .checked_sub(start.elapsed())
            .filter(|t| !t.is_zero())
            .ok_or_else(Error::timeout)
    };
    remaining()?;
    // SAFETY: registration keeps both handle and boxed context alive until after unregistration.
    unsafe {
        check(WlanRegisterNotification(
            registration.client.0,
            WLAN_NOTIFICATION_SOURCE_ACM,
            0,
            Some(notify),
            std::ptr::from_ref(scan).cast(),
            ptr::null(),
            ptr::null_mut(),
        ))?;
        check(WlanScan(
            registration.client.0,
            interface,
            ptr::null(),
            ptr::null(),
            ptr::null(),
        ))?;
    }
    let mut result = scan.result.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let left = remaining()?;
        if let Some(result) = result.take() {
            return result;
        }
        let wait = if cancel.is_some() {
            left.min(Duration::from_millis(25))
        } else {
            left
        };
        result = scan
            .changed
            .wait_timeout(result, wait)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
}
