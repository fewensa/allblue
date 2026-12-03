use crate::{Error, Result};
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub const DEFAULT_RING_CAPACITY: usize = 64 * 1024;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum OverflowPolicy {
    #[default]
    DropOldest,
    Block,
    DropNewest,
    TransportDefault,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Consumer {
    #[default]
    Pending,
    Subscriber,
    Reader,
}

#[derive(Debug)]
struct RingInner {
    bytes: VecDeque<u8>,
    dropped: u64,
    closed: bool,
    consumer: Consumer,
}

/// Bounded FIFO shared by inbound producers and pull readers.
#[derive(Debug)]
pub struct RingBuffer {
    capacity: usize,
    policy: OverflowPolicy,
    inner: Mutex<RingInner>,
    data_cv: Condvar,
    space_cv: Condvar,
}

impl Default for RingBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_RING_CAPACITY, OverflowPolicy::default())
    }
}

impl RingBuffer {
    /// Zero selects the default capacity. Explicit capacities start at 1 KiB.
    pub fn new(capacity: usize, policy: OverflowPolicy) -> Self {
        let capacity = if capacity == 0 {
            DEFAULT_RING_CAPACITY
        } else {
            capacity.max(1024)
        };
        Self {
            capacity,
            policy,
            inner: Mutex::new(RingInner {
                bytes: VecDeque::with_capacity(capacity),
                dropped: 0,
                closed: false,
                consumer: Consumer::Pending,
            }),
            data_cv: Condvar::new(),
            space_cv: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, RingInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn subscribe(&self) {
        let mut inner = self.lock();
        if inner.consumer == Consumer::Pending {
            inner.consumer = Consumer::Subscriber;
        }
        self.space_cv.notify_all();
    }

    pub(crate) fn wait_for_consumer(&self) -> bool {
        let inner = self
            .space_cv
            .wait_while(self.lock(), |i| {
                !i.closed && i.consumer == Consumer::Pending
            })
            .unwrap_or_else(PoisonError::into_inner);
        !inner.closed
    }

    fn reader(&self) -> MutexGuard<'_, RingInner> {
        let mut inner = self.lock();
        if inner.consumer != Consumer::Reader {
            inner.consumer = Consumer::Reader;
            self.space_cv.notify_all();
        }
        inner
    }

    pub fn dropped_inbound_bytes(&self) -> u64 {
        self.lock().dropped
    }

    pub fn push(&self, mut bytes: &[u8]) -> Result<()> {
        let mut inner = self.lock();
        if inner.closed {
            return Err(Error::disconnected());
        }
        while !bytes.is_empty() {
            let space = self.capacity - inner.bytes.len();
            // While the subscriber is the only consumer, its queue applies backpressure.
            // Keep a bounded look-back for a subsequent pull reader. Once it starts,
            // the pull ring applies independent backpressure for the rest of the session.
            let mirror =
                inner.consumer == Consumer::Subscriber && self.policy == OverflowPolicy::Block;
            match if mirror {
                OverflowPolicy::DropOldest
            } else {
                self.policy
            } {
                OverflowPolicy::Block if space == 0 => {
                    inner = self
                        .space_cv
                        .wait(inner)
                        .unwrap_or_else(PoisonError::into_inner);
                    if inner.closed {
                        return Err(Error::disconnected());
                    }
                }
                OverflowPolicy::Block => {
                    let n = space.min(bytes.len());
                    inner.bytes.extend(&bytes[..n]);
                    bytes = &bytes[n..];
                    self.data_cv.notify_all();
                }
                OverflowPolicy::DropOldest | OverflowPolicy::TransportDefault => {
                    let overflow = bytes.len().saturating_sub(space);
                    let evict = inner.bytes.len().min(overflow);
                    inner.bytes.drain(..evict);
                    inner.bytes.extend(&bytes[overflow - evict..]);
                    if !mirror {
                        inner.dropped = inner.dropped.saturating_add(overflow as u64);
                    }
                    self.data_cv.notify_all();
                    break;
                }
                OverflowPolicy::DropNewest => {
                    let n = space.min(bytes.len());
                    inner.bytes.extend(&bytes[..n]);
                    inner.dropped = inner.dropped.saturating_add((bytes.len() - n) as u64);
                    self.data_cv.notify_all();
                    break;
                }
            }
        }
        Ok(())
    }

    fn drain(&self, inner: &mut RingInner, buf: &mut [u8]) -> usize {
        let n = inner.bytes.len().min(buf.len());
        let (first, second) = inner.bytes.as_slices();
        let split = first.len().min(n);
        buf[..split].copy_from_slice(&first[..split]);
        buf[split..n].copy_from_slice(&second[..n - split]);
        inner.bytes.drain(..n);
        if n != 0 {
            self.space_cv.notify_all();
        }
        n
    }

    /// Returns zero when open and empty. After close, readers can drain the tail.
    pub fn try_read(&self, buf: &mut [u8]) -> Result<usize> {
        let mut inner = self.reader();
        if inner.closed && inner.bytes.is_empty() && !buf.is_empty() {
            return Err(Error::disconnected());
        }
        Ok(self.drain(&mut inner, buf))
    }

    fn wait_for_data<'a>(
        &self,
        mut inner: MutexGuard<'a, RingInner>,
        deadline: Option<Instant>,
    ) -> Result<MutexGuard<'a, RingInner>> {
        while inner.bytes.is_empty() {
            if inner.closed {
                return Err(Error::disconnected());
            }
            inner = if let Some(deadline) = deadline {
                let remaining = deadline
                    .checked_duration_since(Instant::now())
                    .ok_or_else(Error::timeout)?;
                self.data_cv
                    .wait_timeout(inner, remaining)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            } else {
                self.data_cv
                    .wait(inner)
                    .unwrap_or_else(PoisonError::into_inner)
            };
        }
        Ok(inner)
    }

    pub fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let deadline = timeout.and_then(|d| Instant::now().checked_add(d));
        let mut inner = self.wait_for_data(self.reader(), deadline)?;
        Ok(self.drain(&mut inner, buf))
    }

    /// Fills the slice incrementally, allowing reads larger than capacity.
    /// On error a prefix can have been filled. An insufficient tail observed
    /// after close is left available for a subsequent ordinary read.
    pub fn read_exact(&self, mut buf: &mut [u8], timeout: Duration) -> Result<()> {
        let deadline = Instant::now().checked_add(timeout);
        let mut inner = self.reader();
        while !buf.is_empty() {
            inner = self.wait_for_data(inner, deadline)?;
            if inner.closed && inner.bytes.len() < buf.len() {
                return Err(Error::disconnected());
            }
            let n = self.drain(&mut inner, buf);
            buf = &mut buf[n..];
        }
        Ok(())
    }

    pub fn clear(&self) {
        self.lock().bytes.clear();
        self.space_cv.notify_all();
    }

    pub fn close(&self) {
        self.lock().closed = true;
        self.data_cv.notify_all();
        self.space_cv.notify_all();
    }
}

#[cfg(test)]
#[path = "../tests/unit/ring_deadline.rs"]
mod deadline_tests;
