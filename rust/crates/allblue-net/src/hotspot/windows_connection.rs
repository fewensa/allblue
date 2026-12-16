use super::*;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, Weak};
use windows_join::{Attempt, Event};

// Serialize local submission and guarded teardown. Native notifications also
// invalidate an older attempt when a different application starts a join.
static ACTIVE: Mutex<Vec<Weak<Watch>>> = Mutex::new(Vec::new());

struct Watch {
    interface: GUID,
    target: String,
    mode: WLAN_CONNECTION_MODE,
    attempt: Attempt,
}

pub(super) struct Registration {
    client: Client,
    watch: Arc<Watch>,
}

// SAFETY: WLAN client handles are not thread-affine. This registration owns its
// handle exclusively and only the synchronized Watch is shared with callbacks.
unsafe impl Send for Registration {}

impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: Unregister outside the callback and drain it before freeing Watch.
        // Client is also closed before watch is dropped if unregistration fails.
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

fn same(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

unsafe extern "system" fn notify(data: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    // SAFETY: WLAN lends the notification and Registration retains the context.
    let (data, watch) = unsafe { (&*data, &*context.cast::<Watch>()) };
    if data.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM
        || !same(&data.InterfaceGuid, &watch.interface)
    {
        return;
    }
    let code = data.NotificationCode as i32;
    let event = if code == wlan_notification_acm_interface_removal {
        Event::Superseded
    } else if code == wlan_notification_acm_disconnected {
        Event::Disconnected
    } else if code == wlan_notification_acm_connection_start
        || code == wlan_notification_acm_connection_complete
    {
        if data.pData.is_null()
            || (data.dwDataSize as usize) < size_of::<WLAN_CONNECTION_NOTIFICATION_DATA>()
        {
            watch.attempt.observe(Event::Superseded);
            return;
        }
        // SAFETY: ACM start and completion provide the checked connection notification.
        let details = unsafe {
            data.pData
                .cast::<WLAN_CONNECTION_NOTIFICATION_DATA>()
                .read_unaligned()
        };
        let matches = details.wlanConnectionMode == watch.mode
            && ssid(&details.dot11Ssid).as_ref() == Some(&watch.target);
        if code == wlan_notification_acm_connection_start {
            Event::Start(matches)
        } else {
            Event::Complete(matches && details.wlanReasonCode == WLAN_REASON_CODE_SUCCESS)
        }
    } else {
        return;
    };
    watch.attempt.observe(event);
}

impl Registration {
    // SAFETY: the profile in params must be valid until WlanConnect returns.
    pub(super) unsafe fn start(
        client: Client,
        interface: GUID,
        target: String,
        params: &WLAN_CONNECTION_PARAMETERS,
    ) -> Result<Self> {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let watch = Arc::new(Watch {
            interface,
            target,
            mode: params.wlanConnectionMode,
            attempt: Attempt::default(),
        });
        let registration = Self { client, watch };
        let watch = &registration.watch;
        // SAFETY: Registration retains the callback context and the caller keeps
        // the connection parameters and profile buffers live through WlanConnect.
        unsafe {
            check(WlanRegisterNotification(
                registration.client.0,
                WLAN_NOTIFICATION_SOURCE_ACM,
                0,
                Some(notify),
                Arc::as_ptr(watch).cast(),
                ptr::null(),
                ptr::null_mut(),
            ))?;
            check(WlanConnect(
                registration.client.0,
                &interface,
                params,
                ptr::null(),
            ))?;
        }
        active.retain(|entry| {
            let Some(previous) = entry.upgrade() else {
                return false;
            };
            if same(&previous.interface, &interface) {
                previous.attempt.observe(Event::Superseded);
                return false;
            }
            true
        });
        active.push(Arc::downgrade(watch));
        Ok(registration)
    }

    pub(super) fn current(&self) -> Result<Option<WifiRadioInfo>> {
        let watch = &self.watch;
        if watch.attempt.ended() {
            return Err(Error::disconnected());
        }
        if !watch.attempt.connected() {
            return Ok(None);
        }
        let current = self.client.associated(&watch.interface);
        if !watch.attempt.connected() {
            return Err(Error::disconnected());
        }
        windows_join::selected(current, &watch.target, watch.mode)
    }

    pub(super) fn disconnect(&self, original: &WifiRadioInfo) -> Result<()> {
        self.try_disconnect(Some(original), None).map(|_| ())
    }

    fn try_disconnect(
        &self,
        original: Option<&WifiRadioInfo>,
        deadline: Option<Instant>,
    ) -> Result<bool> {
        let watch = &self.watch;
        let _active = if deadline.is_some() {
            match ACTIVE.try_lock() {
                Ok(active) => active,
                Err(std::sync::TryLockError::WouldBlock) => return Ok(false),
                Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            }
        } else {
            ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
        };
        if !watch.attempt.connected() {
            return Ok(true);
        }
        let current = self.client.associated(&watch.interface)?;
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return Ok(true);
        }
        if let Some((_, radio, _)) = &current {
            if original.is_some_and(|before| before.bssid != radio.bssid) {
                return Ok(true);
            }
        }
        watch
            .attempt
            .cancel_if_selected(Ok(current), &watch.target, watch.mode, || {
                // SAFETY: fresh profile and generation checks confirm this interface.
                check(unsafe { WlanDisconnect(self.client.0, &watch.interface, ptr::null()) })
            })
    }

    pub(super) fn abandon(self) {
        if self.watch.attempt.ended() {
            return;
        }
        // The API has no request-scoped cancel. Keep observing after the caller
        // returns and never unregister a callback from inside the callback.
        let start = Instant::now();
        let pending = Arc::new(Mutex::new(self));
        let worker = pending.clone();
        let cleanup = move |registration: &Self, budget: Duration| {
            let deadline = start + budget;
            registration.watch.attempt.after_completion(deadline, || {
                registration.try_disconnect(None, Some(deadline))
            });
        };
        if allblue_core::spawn_worker(
            Some("allblue-wlan-cleanup"),
            Box::new(move || {
                cleanup(
                    &worker.lock().unwrap_or_else(|e| e.into_inner()),
                    Duration::from_secs(30),
                );
            }),
        )
        .is_err()
        {
            // Do not make a cancelled caller wait for the full background budget.
            cleanup(
                &pending.lock().unwrap_or_else(|e| e.into_inner()),
                windows_join::CALLER_BUDGET,
            );
        }
    }
}
