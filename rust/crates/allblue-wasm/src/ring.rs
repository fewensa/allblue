//! Bounded `DropOldest` byte ring shared by Track B and isolated Track A watchers.

use crate::types::DEFAULT_RING_CAPACITY;
use std::collections::VecDeque;

/// Single-threaded bounded FIFO byte ring using `DropOldest` overflow semantics.
#[derive(Debug)]
pub(crate) struct ByteRing {
    capacity: usize,
    bytes: VecDeque<u8>,
    dropped: u64,
}

impl ByteRing {
    /// Creates a ring with `capacity` bytes (`0` selects [`DEFAULT_RING_CAPACITY`]).
    pub(crate) fn new(capacity: usize) -> Self {
        let capacity = if capacity == 0 {
            DEFAULT_RING_CAPACITY
        } else {
            capacity
        };
        Self {
            capacity,
            bytes: VecDeque::new(),
            dropped: 0,
        }
    }

    /// Appends `data`, evicting the oldest bytes when the ring is full.
    pub(crate) fn push(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let space = self.capacity.saturating_sub(self.bytes.len());
        let overflow = data.len().saturating_sub(space);
        let evict = self.bytes.len().min(overflow);
        if evict > 0 {
            self.bytes.drain(..evict);
        }
        let skip = overflow.saturating_sub(evict);
        if let Some(tail) = data.get(skip..) {
            self.bytes.extend(tail);
        }
        self.dropped = self.dropped.saturating_add(overflow as u64);
    }

    /// Reads up to `out.len()` buffered bytes into `out` and returns the count read.
    pub(crate) fn try_read(&mut self, out: &mut [u8]) -> usize {
        let count = self.bytes.len().min(out.len());
        if count == 0 {
            return 0;
        }
        let (first, second) = self.bytes.as_slices();
        let split = first.len().min(count);
        out[..split].copy_from_slice(&first[..split]);
        if count > split {
            out[split..count].copy_from_slice(&second[..count - split]);
        }
        self.bytes.drain(..count);
        count
    }

    /// Discards all currently buffered bytes without resetting `dropped`.
    pub(crate) fn clear(&mut self) {
        self.bytes.clear();
    }

    /// Returns the number of unread bytes currently buffered.
    pub(crate) fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Returns the cumulative number of bytes evicted by `DropOldest` overflow.
    pub(crate) fn dropped_bytes(&self) -> u64 {
        self.dropped
    }
}
