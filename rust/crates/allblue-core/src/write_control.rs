use crate::{Error, ErrorCode, Result};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Deadline and cancellation signal for one write. Clones refer to the same write.
#[derive(Clone, Debug)]
pub struct WriteControl {
    deadline: Instant,
    cancelled: Arc<OnceLock<Instant>>,
}

impl WriteControl {
    pub fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            cancelled: Arc::new(OnceLock::new()),
        }
    }

    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    /// Request cancellation of this write without closing its channel.
    pub fn cancel(&self) {
        self.cancelled.get_or_init(Instant::now);
    }

    pub fn check(&self) -> Result<()> {
        self.check_at(Instant::now())
    }

    /// Check whether an operation reached this point before cancellation or expiry.
    pub fn check_at(&self, at: Instant) -> Result<()> {
        if self
            .cancelled
            .get()
            .is_some_and(|&t| t <= at && t < self.deadline)
        {
            return Err(Error::cancelled("Write cancelled"));
        }
        if at >= self.deadline {
            return Err(Error::new(ErrorCode::Timeout, "Write deadline expired"));
        }
        Ok(())
    }

    /// Upper bound for one blocking wait. Periodic wakes observe cancellation
    /// even when the underlying wait is also driven by an independent OS event.
    pub fn wait_slice(&self) -> Duration {
        self.deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(5))
    }
}
