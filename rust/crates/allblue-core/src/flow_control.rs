use crate::{Error, ErrorCode, RawDriver, Result, WriteControl};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

#[repr(i32)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriteMode {
    #[default]
    Default = 0,
    SinglePacket = 1,
    Chunked = 2,
    IvtFf03 = 3,
    // Values 4 through 999 are reserved for built-in protocols.
    CustomFlow = 1000,
}

impl WriteMode {
    pub fn resolve(self, configured: Self) -> Self {
        match (self, configured) {
            (Self::Default, Self::Default) => Self::Chunked,
            (Self::Default, mode) => mode,
            (mode, _) => mode,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FlowDecision {
    pub credit_delta: i32,
    pub new_mtu: Option<usize>,
}

pub trait FlowController: Send + Sync + 'static {
    fn parse_flow_packet(&self, packet: &[u8]) -> FlowDecision;
}

#[derive(Clone)]
pub struct CustomFlowConfig {
    pub initial_credits: u32,
    pub initial_mtu: Option<usize>,
    pub controller: Arc<dyn FlowController>,
}

struct Balance {
    credits: u32,
    mtu: Option<usize>,
}

impl Balance {
    fn new(credits: u32, mtu: Option<usize>) -> Self {
        Self {
            credits,
            mtu: mtu.filter(|&mtu| mtu > 0),
        }
    }

    fn apply(&mut self, decision: FlowDecision) {
        self.credits = self.credits.saturating_add_signed(decision.credit_delta);
        if let Some(mtu) = decision.new_mtu.filter(|&n| n > 0) {
            self.mtu = Some(mtu);
        }
    }
}

struct FlowInner {
    ready: bool,
    disconnected: bool,
    ivt: Balance,
    custom: Option<(Arc<CustomFlowConfig>, Balance)>,
}

pub struct FlowGate {
    inner: Mutex<FlowInner>,
    changed: Condvar,
}

impl FlowGate {
    pub fn new(
        is_write_ready: bool,
        ivt_initial_credits: u32,
        ivt_initial_mtu: Option<usize>,
    ) -> Self {
        Self {
            inner: Mutex::new(FlowInner {
                ready: is_write_ready,
                disconnected: false,
                ivt: Balance::new(ivt_initial_credits, ivt_initial_mtu),
                custom: None,
            }),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, FlowInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn wait_between_chunks(
        &self,
        delay: Duration,
        control: Option<&WriteControl>,
        cancellation: &crate::WriteCancellation,
    ) -> Result<()> {
        let start = Instant::now();
        let mut inner = self.lock();
        loop {
            if inner.disconnected {
                return Err(Error::disconnected());
            }
            if let Some(control) = control {
                control.check()?;
            }
            cancellation.check()?;
            let remaining = delay.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Ok(());
            }
            let wait = control.map_or(remaining, |c| remaining.min(c.wait_slice()));
            inner = self
                .changed
                .wait_timeout(inner, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    pub(crate) fn ivt_peer_limit(&self) -> Option<usize> {
        self.lock().ivt.mtu
    }

    pub(crate) fn wake_writes(&self) {
        let _inner = self.lock();
        self.changed.notify_all();
    }

    pub fn set_write_ready(&self, ready: bool) {
        self.lock().ready = ready;
        self.changed.notify_all();
    }

    pub fn disconnect(&self) {
        self.lock().disconnected = true;
        self.changed.notify_all();
    }

    pub fn set_custom_flow(&self, config: Option<CustomFlowConfig>) {
        let next = config.map(|cfg| {
            let balance = Balance::new(cfg.initial_credits, cfg.initial_mtu);
            (Arc::new(cfg), balance)
        });
        let old = std::mem::replace(&mut self.lock().custom, next);
        self.changed.notify_all();
        drop(old);
    }

    pub(crate) fn current_controller(&self) -> Option<std::sync::Weak<CustomFlowConfig>> {
        self.lock()
            .custom
            .as_ref()
            .map(|(config, _)| Arc::downgrade(config))
    }

    pub(crate) fn apply_deferred(
        &self,
        controller: &std::sync::Weak<CustomFlowConfig>,
        decision: FlowDecision,
    ) {
        if let Some((current, balance)) = &mut self.lock().custom {
            if std::ptr::eq(Arc::as_ptr(current), controller.as_ptr()) {
                balance.apply(decision);
                self.changed.notify_all();
            }
        }
    }

    pub fn on_flow_frame(&self, bytes: &[u8]) {
        let config = {
            let mut inner = self.lock();
            if inner.disconnected {
                return;
            }
            let decision = match bytes {
                [1, delta, ..] => Some(FlowDecision {
                    credit_delta: i32::from(*delta),
                    new_mtu: None,
                }),
                [2, low, high, ..] => Some(FlowDecision {
                    credit_delta: 0,
                    new_mtu: Some(u16::from_le_bytes([*low, *high]) as usize),
                }),
                _ => None,
            };
            if let Some(decision) = decision {
                inner.ivt.apply(decision);
                self.changed.notify_all();
            }
            inner.custom.as_ref().map(|(cfg, _)| cfg.clone())
        };
        if let Some(config) = config {
            let decision = config.controller.parse_flow_packet(bytes);
            // A parser may replace itself. Never credit its successor.
            self.apply_deferred(&Arc::downgrade(&config), decision);
        }
    }

    /// Waits for OS readiness and, for credit-based modes, reserves one credit.
    /// Pass a resolved mode. The permit carries the MTU at reservation time.
    pub fn reserve(&self, mode: WriteMode, timeout: Option<Duration>) -> Result<WritePermit<'_>> {
        self.reserve_write(mode, timeout, false, None, None)
    }

    pub(crate) fn reserve_write(
        &self,
        mode: WriteMode,
        timeout: Option<Duration>,
        fallback: bool,
        control: Option<&WriteControl>,
        cancellation: Option<&crate::WriteCancellation>,
    ) -> Result<WritePermit<'_>> {
        let started = Instant::now();
        let mut inner = self.lock();
        loop {
            if inner.disconnected {
                return Err(Error::disconnected());
            }
            if let Some(cancellation) = cancellation {
                cancellation.check()?;
            }
            if let Some(control) = control {
                control.check()?;
            }
            // A controlled transport applies its operation-specific readiness at submission.
            let ready = control.is_some() || inner.ready;
            let (balance, custom) = match mode {
                WriteMode::IvtFf03 => (Some(&mut inner.ivt), None),
                WriteMode::CustomFlow => {
                    let (cfg, balance) = inner.custom.as_mut().ok_or_else(|| {
                        Error::new(ErrorCode::Unsupported, "Custom flow is not configured")
                    })?;
                    (Some(balance), Some(cfg))
                }
                WriteMode::Default => {
                    return Err(Error::new(ErrorCode::InvalidArg, "Unresolved write mode"))
                }
                _ => (None, None),
            };
            if ready && balance.as_ref().is_none_or(|b| b.credits > 0) {
                let peer_mtu = balance.and_then(|b| {
                    b.credits -= 1;
                    b.mtu
                });
                return Ok(WritePermit {
                    gate: self,
                    mode,
                    custom: custom.map(|cfg| cfg.clone()),
                    peer_mtu,
                    committed: false,
                });
            }
            let stall_remaining = if let Some(timeout) = timeout {
                let elapsed = started.elapsed();
                if fallback && mode == WriteMode::IvtFf03 && ready && elapsed >= timeout {
                    return Ok(WritePermit {
                        gate: self,
                        mode: WriteMode::Chunked,
                        custom: None,
                        peer_mtu: None,
                        committed: false,
                    });
                }
                Some(
                    timeout
                        .checked_sub(elapsed)
                        .filter(|d| !d.is_zero())
                        .ok_or_else(|| {
                            Error::new(ErrorCode::Timeout, "Write readiness timed out")
                        })?,
                )
            } else {
                None
            };
            let wait = control.map_or(stall_remaining, |control| {
                let slice = control.wait_slice();
                Some(stall_remaining.map_or(slice, |remaining| remaining.min(slice)))
            });
            inner = if let Some(remaining) = wait {
                self.changed
                    .wait_timeout(inner, remaining)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            } else {
                self.changed
                    .wait(inner)
                    .unwrap_or_else(PoisonError::into_inner)
            };
        }
    }
}

/// Dropping an unused permit refunds its credit to the original protocol.
#[must_use]
pub struct WritePermit<'a> {
    gate: &'a FlowGate,
    mode: WriteMode,
    custom: Option<Arc<CustomFlowConfig>>,
    peer_mtu: Option<usize>,
    committed: bool,
}

impl WritePermit<'_> {
    pub(crate) fn mode(&self) -> WriteMode {
        self.mode
    }

    pub fn peer_mtu(&self) -> Option<usize> {
        self.peer_mtu
    }

    pub fn write_packet(self, driver: &dyn RawDriver, packet: &[u8]) -> Result<usize> {
        self.finish(driver.write_packet(packet))
    }
    pub(crate) fn finish(mut self, result: Result<usize>) -> Result<usize> {
        self.committed = result
            .as_ref()
            .err()
            .is_none_or(|e| e.delivery_unknown() || e.bytes_written() != 0);
        result
    }
}

impl Drop for WritePermit<'_> {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        let mut inner = self.gate.lock();
        let balance = match self.mode {
            WriteMode::IvtFf03 => Some(&mut inner.ivt),
            WriteMode::CustomFlow => inner.custom.as_mut().and_then(|(cfg, b)| {
                self.custom
                    .as_ref()
                    .filter(|original| Arc::ptr_eq(cfg, original))
                    .map(|_| b)
            }),
            _ => None,
        };
        if let Some(balance) = balance {
            balance.credits = balance.credits.saturating_add(1);
            self.gate.changed.notify_all();
        }
    }
}
