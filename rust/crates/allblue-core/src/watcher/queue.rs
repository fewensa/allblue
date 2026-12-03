use super::{lock, Error, Result, DEFAULT_CAPACITY};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, PoisonError},
};

pub(super) struct Items<T> {
    pub(super) dropped: u64,
    pub(super) fifo: VecDeque<T>,
    pub(super) terminal: Option<Error>,
}

/// Capacity counts events. A slow consumer loses its oldest queued event.
pub(super) struct Queue<T> {
    capacity: usize,
    drop_newest: bool,
    pub(super) block: bool,
    pub(super) items: Mutex<Items<T>>,
    pub(super) changed: Condvar,
    #[cfg(feature = "async")]
    waker: atomic_waker::AtomicWaker,
}

impl<T> Queue<T> {
    pub(super) fn new(options: super::WatcherOptions) -> Arc<Self> {
        Arc::new(Self {
            block: options.overflow == crate::OverflowPolicy::Block,
            drop_newest: options.overflow == crate::OverflowPolicy::DropNewest,
            capacity: if options.capacity == 0 {
                DEFAULT_CAPACITY
            } else {
                options.capacity
            },
            items: Mutex::new(Items {
                dropped: 0,
                fifo: VecDeque::new(),
                terminal: None,
            }),
            changed: Condvar::new(),
            #[cfg(feature = "async")]
            waker: atomic_waker::AtomicWaker::new(),
        })
    }

    pub(super) fn update(&self, item: Option<T>, terminal: Option<Error>) -> bool {
        let mut items = lock(&self.items);
        if self.block && item.is_some() && terminal.is_none() {
            items = self
                .changed
                .wait_while(items, |i| {
                    i.terminal.is_none() && i.fifo.len() == self.capacity
                })
                .unwrap_or_else(PoisonError::into_inner);
        }
        if items.terminal.is_some() {
            return false;
        }
        let ring = items.fifo.is_empty() || terminal.is_some();
        if let Some(item) = item {
            if items.fifo.len() == self.capacity {
                items.dropped += 1;
                if self.drop_newest && terminal.is_none() {
                    return false;
                }
                items.fifo.pop_front();
            }
            items.fifo.push_back(item);
        }
        items.terminal = terminal;
        drop(items);
        self.changed.notify_all();
        #[cfg(feature = "async")]
        self.waker.wake();
        ring
    }

    pub(super) fn try_next(&self) -> Result<Option<T>> {
        let mut items = lock(&self.items);
        if let Some(item) = items.fifo.pop_front() {
            if self.block {
                self.changed.notify_all();
            }
            return Ok(Some(item));
        }
        match &items.terminal {
            Some(err) => Err(err.clone()),
            None => Ok(None),
        }
    }

    pub(super) fn next(&self) -> Option<T> {
        let item = self
            .changed
            .wait_while(lock(&self.items), |i| {
                i.fifo.is_empty() && i.terminal.is_none()
            })
            .unwrap_or_else(PoisonError::into_inner)
            .fifo
            .pop_front();
        if self.block {
            self.changed.notify_all();
        }
        item
    }

    #[cfg(feature = "async")]
    pub(super) fn poll(&self, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<T>> {
        use std::task::Poll;
        self.waker.register(cx.waker());
        match self.try_next() {
            Ok(Some(item)) => Poll::Ready(Some(item)),
            Ok(None) => Poll::Pending,
            Err(_) => Poll::Ready(None),
        }
    }
}
