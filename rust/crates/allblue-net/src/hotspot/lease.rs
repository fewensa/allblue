use super::*;
use allblue_core::{Error, ErrorCode, OpenControl, Result};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

type LossHandler = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct State {
    #[cfg(target_os = "android")]
    framework_session: Option<i32>,
    users: BTreeMap<u64, Option<LossHandler>>,
    requested: u64,
    observed: u64,
    observation: Option<Result<WifiHotspotInfo>>,
    delivered: bool,
    lost: bool,
    finished: bool,
    worker: Option<std::thread::ThreadId>,
}

struct Association {
    request: WifiHotspotConfig,
    stop: WifiJoinCancellation,
    state: Mutex<State>,
    changed: Condvar,
}
impl Association {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn compatible(&self, cfg: &WifiHotspotConfig) -> bool {
        self.request.ssid == cfg.ssid
            && self.request.security == cfg.security
            && self.request.passphrase == cfg.passphrase
            && self.request.join_once == cfg.join_once
    }
    fn observe(&self, session: &WifiHotspotSession, ticket: u64) -> bool {
        let result = session
            .observe(&self.stop)
            .and_then(|current| match current {
                Some(info)
                    if info.ssid.is_empty()
                        || (session.info().bssid.is_some() && info.bssid.is_none()) =>
                {
                    Err(Error::new(
                        ErrorCode::Permission,
                        "Wi-Fi identity is hidden",
                    ))
                }
                Some(info) if same_network(session.info(), &info) => Ok(info),
                _ => Err(Error::disconnected()),
            });
        let mut state = self.lock();
        state.lost = result
            .as_ref()
            .is_err_and(|e| e.code() == ErrorCode::Disconnected);
        state.observation = Some(result);
        state.observed = ticket;
        self.changed.notify_all();
        if !state.lost {
            return true;
        }
        let handlers: Vec<_> = state.users.values().flatten().cloned().collect();
        drop(state);
        for handler in handlers {
            handler();
        }
        false
    }
    fn run(
        &self,
        interactive: bool,
        join: impl FnOnce(WifiHotspotConfig, bool) -> Result<WifiHotspotSession> + Send + 'static,
    ) {
        self.lock().worker = Some(std::thread::current().id());
        let mut cfg = self.request.clone();
        cfg.cancellation = Some(self.stop.clone());
        let result = self.stop.check().and_then(|()| join(cfg, interactive));
        match result {
            Ok(mut session) => {
                {
                    let mut state = self.lock();
                    #[cfg(target_os = "android")]
                    {
                        state.framework_session = session.framework_session;
                    }
                    while !state.users.is_empty() {
                        let ticket = state.requested;
                        drop(state);
                        if !self.observe(&session, ticket) {
                            break;
                        }
                        state = self.lock();
                        if state.users.is_empty() {
                            break;
                        }
                        if state.requested == ticket {
                            state = self
                                .changed
                                .wait_timeout(state, Duration::from_millis(500))
                                .unwrap_or_else(|e| e.into_inner())
                                .0;
                        }
                    }
                }
                // A successful network lookup alone does not publish an association.
                // Decide under the same lock as delivery, then release outside it.
                let delivered = self.lock().delivered;
                if !delivered {
                    let _ = session.finish(true);
                }
                // Release the OS request before allowing a replacement on this radio.
            }
            Err(error) => self.lock().observation = Some(Err(error)),
        }
        self.lock().finished = true;
        self.changed.notify_all();
    }
}

fn same_network(original: &WifiHotspotInfo, current: &WifiHotspotInfo) -> bool {
    original.ssid == current.ssid
        && original.binding.interface_index == current.binding.interface_index
        && original.binding.interface_name == current.binding.interface_name
        && original.binding.android_network_handle == current.binding.android_network_handle
        && original.bssid.as_deref().is_none_or(|b| {
            current
                .bssid
                .as_deref()
                .is_some_and(|c| b.eq_ignore_ascii_case(c))
        })
}

struct Reference {
    association: Arc<Association>,
    ticket: u64,
    live: bool,
}
impl Drop for Reference {
    fn drop(&mut self) {
        let group = &self.association;
        let mut state = group.lock();
        state.users.remove(&self.ticket);
        if state.users.is_empty() {
            group.stop.cancel();
            group.changed.notify_all();
            // A cancelled pending open returns promptly. A last live channel
            // closing off the monitor thread waits for OS ownership to be released.
            if self.live && state.worker != Some(std::thread::current().id()) {
                drop(
                    group
                        .changed
                        .wait_while(state, |s| !s.finished)
                        .unwrap_or_else(|e| e.into_inner()),
                );
            }
        }
    }
}

/// A socket or explicit process-binding owner's reference to a confirmed association.
pub struct HotspotLease {
    reference: Reference,
    info: WifiHotspotInfo,
}
impl HotspotLease {
    #[cfg(target_os = "android")]
    pub(crate) fn framework_session(&self) -> Result<i32> {
        self.reference
            .association
            .lock()
            .framework_session
            .ok_or_else(Error::disconnected)
    }

    pub fn info(&self) -> &WifiHotspotInfo {
        &self.info
    }
    /// Install this owner's loss observer, including a loss during socket setup.
    pub fn on_lost(&self, handler: impl Fn() + Send + Sync + 'static) -> Result<()> {
        let mut state = self.reference.association.lock();
        if state.lost {
            return Err(Error::disconnected());
        }
        state
            .users
            .insert(self.reference.ticket, Some(Arc::new(handler)));
        Ok(())
    }
}

type Pool = Mutex<Weak<Association>>;
static RADIO: Pool = Mutex::new(Weak::new());

#[cfg(any(test, not(target_os = "android")))]
pub(super) enum ConfigAction {
    Remove,
    Keep,
}

#[cfg(any(test, not(target_os = "android")))]
fn borrow_matching(
    cfg: &WifiHotspotConfig,
    matching: impl FnOnce(&SsidMatch) -> Result<Option<WifiHotspotInfo>>,
    release: Option<impl Fn(ConfigAction) + Send + 'static>,
) -> Result<Option<WifiHotspotSession>> {
    let Some(info) = matching(&cfg.ssid)? else {
        return Ok(None);
    };
    let Some(release) = release else {
        return Ok(Some(WifiHotspotSession::new(info, || Ok(()))));
    };
    // Only iOS can remove just this app's configuration on a borrowed network.
    let temporary = cfg.join_once;
    Ok(Some(WifiHotspotSession::with_rollback(
        info,
        move |rollback| {
            if temporary {
                release(ConfigAction::Remove);
            } else if !rollback {
                release(ConfigAction::Keep);
            }
            Ok(())
        },
    )))
}

fn join(cfg: WifiHotspotConfig, interactive: bool) -> Result<WifiHotspotSession> {
    #[cfg(target_os = "android")]
    let borrowed = platform::borrow(&cfg.ssid)?;
    #[cfg(not(target_os = "android"))]
    let borrowed = {
        #[cfg(target_os = "ios")]
        let release = Some(platform::reserve(&cfg)?);
        #[cfg(not(target_os = "ios"))]
        let release: Option<fn(ConfigAction)> = None;
        borrow_matching(&cfg, platform::matching, release)?
    };
    if let Some(session) = borrowed {
        return Ok(session);
    }
    if !interactive {
        return Err(Error::new(
            ErrorCode::Permission,
            "Wi-Fi association requires an interactive open",
        ));
    }
    #[cfg(target_vendor = "apple")]
    {
        platform::associate(cfg)
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        WifiHotspot::connect(cfg)
    }
}

/// Check the requested association without joining or taking an ownership reference.
pub fn association_ready(cfg: &WifiHotspotConfig) -> Result<bool> {
    cfg.validate()?;
    let group = RADIO.lock().unwrap_or_else(|e| e.into_inner()).upgrade();
    if let Some(group) = group {
        let mut state = group.lock();
        if !state.finished {
            if state.users.is_empty()
                || state.lost
                || !group.compatible(cfg)
                || state.observation.is_none()
            {
                return Ok(false);
            }
            state.requested += 1;
            let ticket = state.requested;
            group.changed.notify_all();
            let start = Instant::now();
            while !state.finished
                && !state.lost
                && !state.users.is_empty()
                && state.observed < ticket
            {
                if let Some(token) = &cfg.cancellation {
                    token.check()?;
                }
                let left = cfg
                    .timeout
                    .checked_sub(start.elapsed())
                    .ok_or_else(Error::timeout)?;
                state = group
                    .changed
                    .wait_timeout(state, left.min(Duration::from_millis(25)))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            if state.finished || state.lost || state.users.is_empty() {
                return Ok(false);
            }
            return state.observation.as_ref().map_or(Ok(false), |r| {
                r.as_ref().map(|_| true).map_err(Clone::clone)
            });
        }
    }
    Ok(platform::matching(&cfg.ssid)?.is_some())
}

pub fn acquire(cfg: WifiHotspotConfig, interactive: bool) -> Result<HotspotLease> {
    acquire_with_control(cfg, interactive, &OpenControl::new(None)?)
}

pub fn acquire_with_control(
    cfg: WifiHotspotConfig,
    interactive: bool,
    control: &OpenControl,
) -> Result<HotspotLease> {
    acquire_from(&RADIO, cfg, interactive, control, join)
}

fn acquire_from(
    pool: &Pool,
    cfg: WifiHotspotConfig,
    interactive: bool,
    control: &OpenControl,
    join: impl FnOnce(WifiHotspotConfig, bool) -> Result<WifiHotspotSession> + Send + 'static,
) -> Result<HotspotLease> {
    cfg.validate()?;
    let start = Instant::now();
    let budget = || -> Result<Duration> {
        if let Some(cancel) = &cfg.cancellation {
            cancel.check()?;
        }
        let left = cfg
            .timeout
            .checked_sub(start.elapsed())
            .filter(|t| !t.is_zero())
            .ok_or_else(Error::timeout)?;
        Ok(left
            .min(control.remaining()?.unwrap_or(left))
            .min(Duration::from_millis(25)))
    };
    let mut reference = loop {
        let wait = budget()?;
        let mut slot = pool.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(group) = slot.upgrade() {
            let mut state = group.lock();
            if !state.finished {
                if state.users.is_empty() || state.lost {
                    drop(slot);
                    drop(
                        group
                            .changed
                            .wait_timeout(state, wait)
                            .unwrap_or_else(|e| e.into_inner()),
                    );
                    continue;
                }
                if !group.compatible(&cfg) {
                    return Err(Error::new(ErrorCode::Busy, "A different hotspot is in use"));
                }
                state.requested += 1;
                let ticket = state.requested;
                state.users.insert(ticket, None);
                drop(state);
                group.changed.notify_all();
                break Reference {
                    association: group,
                    ticket,
                    live: false,
                };
            }
        }
        let mut request = cfg.clone();
        request.cancellation = None;
        let group = Arc::new(Association {
            request,
            stop: Default::default(),
            changed: Condvar::new(),
            state: Mutex::new(State {
                requested: 1,
                users: BTreeMap::from([(1, None)]),
                ..Default::default()
            }),
        });
        let worker = group.clone();
        allblue_core::spawn_worker(
            Some("allblue-hotspot"),
            Box::new(move || worker.run(interactive, join)),
        )
        .map_err(crate::socket_sys::error)?;
        *slot = Arc::downgrade(&group);
        break Reference {
            association: group,
            ticket: 1,
            live: false,
        };
    };
    let group = &reference.association;
    let mut state = group.lock();
    loop {
        let wait = budget()?;
        if state.finished || state.lost || state.observed >= reference.ticket {
            let info = state
                .observation
                .as_ref()
                .ok_or_else(Error::disconnected)?
                .clone()?;
            state.delivered = true;
            drop(state);
            reference.live = true;
            return Ok(HotspotLease { reference, info });
        }
        state = group
            .changed
            .wait_timeout(state, wait)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
}

#[cfg(test)]
#[path = "lease_tests.rs"]
mod tests;
