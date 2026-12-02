use crate::{
    ALLBlueDevice, ConnectionState, DiscoveryBackend, DiscoverySink, Error, ErrorCode, Result,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

mod packets;
pub use packets::{Packet, PacketCallback, PacketSource, PacketWatcher};

const DEFAULT_CAPACITY: usize = 256;
type Doorbell = Box<dyn Fn() + Send + Sync>;
type DataCallback = Box<dyn Fn(&[u8]) + Send + Sync>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Items<T> {
    fifo: VecDeque<T>,
    terminal: Option<Error>,
}

/// Capacity counts events. A slow consumer loses its oldest queued event.
struct Queue<T> {
    capacity: usize,
    items: Mutex<Items<T>>,
    changed: Condvar,
    bell: Option<Doorbell>,
    #[cfg(feature = "async")]
    waker: atomic_waker::AtomicWaker,
}

impl<T> Queue<T> {
    fn new(capacity: usize, bell: Option<Doorbell>) -> Arc<Self> {
        Arc::new(Self {
            capacity: if capacity == 0 {
                DEFAULT_CAPACITY
            } else {
                capacity
            },
            items: Mutex::new(Items {
                fifo: VecDeque::new(),
                terminal: None,
            }),
            changed: Condvar::new(),
            bell,
            #[cfg(feature = "async")]
            waker: atomic_waker::AtomicWaker::new(),
        })
    }

    fn update(&self, item: Option<T>, terminal: Option<Error>) {
        let mut items = lock(&self.items);
        if items.terminal.is_some() {
            return;
        }
        let ring = items.fifo.is_empty() || terminal.is_some();
        if let Some(item) = item {
            if items.fifo.len() == self.capacity {
                items.fifo.pop_front();
            }
            items.fifo.push_back(item);
        }
        items.terminal = terminal;
        drop(items);
        self.changed.notify_all();
        #[cfg(feature = "async")]
        self.waker.wake();
        if ring {
            if let Some(bell) = &self.bell {
                bell();
            }
        }
    }

    fn try_next(&self) -> Result<Option<T>> {
        let mut items = lock(&self.items);
        if let Some(item) = items.fifo.pop_front() {
            return Ok(Some(item));
        }
        match &items.terminal {
            Some(err) => Err(err.clone()),
            None => Ok(None),
        }
    }

    fn next(&self) -> Option<T> {
        self.changed
            .wait_while(lock(&self.items), |i| {
                i.fifo.is_empty() && i.terminal.is_none()
            })
            .unwrap_or_else(PoisonError::into_inner)
            .fifo
            .pop_front()
    }

    #[cfg(feature = "async")]
    fn poll(&self, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<T>> {
        use std::task::Poll;
        self.waker.register(cx.waker());
        match self.try_next() {
            Ok(Some(item)) => Poll::Ready(Some(item)),
            Ok(None) => Poll::Pending,
            Err(_) => Poll::Ready(None),
        }
    }
}

#[derive(Clone, Copy)]
enum Event<'a> {
    Data(&'a [u8], Option<PacketSource>, bool),
    State(ConnectionState),
    Device(&'a ALLBlueDevice),
    End {
        error: &'a Error,
        disconnected: bool,
    },
}

struct Entry {
    id: u64,
    active: AtomicBool,
    in_flight: AtomicUsize,
    dispatch: Box<dyn Fn(Event<'_>) + Send + Sync>,
}

#[derive(Default)]
struct Registry {
    entries: Arc<Vec<Arc<Entry>>>,
    last_id: u64,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    active_watchers: AtomicUsize,
    registry: Mutex<Registry>,
    drain_cv: Condvar,
}

thread_local! {
    // Include outer invocations when a callback synchronously publishes again.
    static CURRENT_WATCH_ID: RefCell<Vec<(usize, u64)>> = const { RefCell::new(Vec::new()) };
}

struct Invocation<'a> {
    hub: &'a Shared,
    entry: &'a Entry,
}

impl Drop for Invocation<'_> {
    fn drop(&mut self) {
        CURRENT_WATCH_ID.with_borrow_mut(|stack| stack.pop());
        let mut reg = lock(&self.hub.registry);
        if self.entry.in_flight.fetch_sub(1, Ordering::Relaxed) == 1
            && !self.entry.active.load(Ordering::Relaxed)
        {
            Arc::make_mut(&mut reg.entries).retain(|e| e.id != self.entry.id);
            self.hub.drain_cv.notify_all();
        }
    }
}

impl Shared {
    fn add(&self, dispatch: impl Fn(Event<'_>) + Send + Sync + 'static) -> Result<u64> {
        let mut reg = lock(&self.registry);
        if reg.closed {
            return Err(Error::disconnected());
        }
        let id = reg
            .last_id
            .checked_add(1)
            .ok_or_else(|| Error::new(ErrorCode::Internal, "Watcher IDs exhausted"))?;
        reg.last_id = id;
        Arc::make_mut(&mut reg.entries).push(Arc::new(Entry {
            id,
            dispatch: Box::new(dispatch),
            active: AtomicBool::new(true),
            in_flight: AtomicUsize::new(0),
        }));
        self.active_watchers.fetch_add(1, Ordering::Release);
        Ok(id)
    }

    fn current(&self, id: Option<u64>) -> bool {
        let hub = self as *const Self as usize;
        CURRENT_WATCH_ID.with_borrow(|stack| {
            stack
                .iter()
                .any(|&(h, i)| h == hub && id.is_none_or(|id| id == i))
        })
    }

    fn invoke(&self, entry: &Entry, event: Event<'_>) {
        CURRENT_WATCH_ID
            .with_borrow_mut(|stack| stack.push((self as *const Self as usize, entry.id)));
        let _invocation = Invocation { hub: self, entry };
        (entry.dispatch)(event);
    }

    fn publish(&self, event: Event<'_>) {
        if self.active_watchers.load(Ordering::Acquire) == 0 {
            return;
        }
        let entries = lock(&self.registry).entries.clone();
        for entry in entries.iter() {
            // Reserve only the callback about to run. An earlier callback can
            // synchronously cancel another entry in this same snapshot.
            let reg = lock(&self.registry);
            if reg.closed || !entry.active.load(Ordering::Relaxed) {
                continue;
            }
            entry.in_flight.fetch_add(1, Ordering::Relaxed);
            drop(reg);
            self.invoke(entry, event);
        }
    }

    fn finish(&self, entry: &Entry, error: &Error, disconnected: bool) {
        let reg = lock(&self.registry);
        if !entry.active.swap(false, Ordering::Relaxed) {
            return;
        }
        self.active_watchers.fetch_sub(1, Ordering::Release);
        entry.in_flight.fetch_add(1, Ordering::Relaxed);
        drop(reg);
        self.invoke(
            entry,
            Event::End {
                error,
                disconnected,
            },
        );
    }

    fn drain(&self, entry: &Entry) {
        drop(
            self.drain_cv
                .wait_while(lock(&self.registry), |_| {
                    entry.in_flight.load(Ordering::Relaxed) != 0
                })
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    fn unwatch(&self, id: u64) -> Result<()> {
        let entry = lock(&self.registry)
            .entries
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown watcher"))?;
        self.finish(&entry, &Error::disconnected(), false);
        if !self.current(Some(id)) {
            self.drain(&entry);
        }
        Ok(())
    }

    fn close(&self, error: &Error) {
        let entries = {
            let mut reg = lock(&self.registry);
            reg.closed = true;
            reg.entries.clone()
        };
        for entry in entries.iter() {
            self.finish(entry, error, true);
        }
        // Two callbacks can both close this hub. Only external callers can
        // wait for the entire snapshot without forming a cycle.
        if !self.current(None) {
            for entry in entries.iter() {
                self.drain(entry);
            }
        }
    }
}

/// Track A broadcast subscriptions for one channel.
#[derive(Clone, Default)]
pub struct WatchHub(Arc<Shared>);

impl WatchHub {
    pub fn active_watchers(&self) -> usize {
        self.0.active_watchers.load(Ordering::Acquire)
    }

    pub fn push_data(&self, bytes: &[u8]) {
        self.push_packet(bytes, None);
    }

    pub fn push_state(&self, state: ConnectionState) {
        if state == ConnectionState::Disconnected {
            self.close();
        } else {
            self.0.publish(Event::State(state));
        }
    }

    pub fn close(&self) {
        self.0.close(&Error::disconnected());
    }
    pub fn unwatch(&self, id: u64) -> Result<()> {
        self.0.unwatch(id)
    }

    pub fn watch_with_callback(&self, cb: DataCallback) -> Result<u64> {
        self.0.add(move |event| {
            if let Event::Data(bytes, _, false) = event {
                if !bytes.is_empty() {
                    cb(bytes);
                }
            }
        })
    }

    pub fn watch_state_with_callback(
        &self,
        cb: Box<dyn Fn(ConnectionState) + Send + Sync>,
    ) -> Result<u64> {
        self.0.add(move |event| match event {
            Event::State(state) => cb(state),
            Event::End {
                disconnected: true, ..
            } => cb(ConnectionState::Disconnected),
            _ => {}
        })
    }

    pub fn watch(&self) -> Watcher {
        Watcher(self.data_queue(0, None))
    }

    /// Capacity is measured in chunks. Zero selects 256 chunks. A full
    /// queue evicts its oldest chunk without blocking the producer.
    pub fn open_doorbell_watcher(
        &self,
        capacity: usize,
        on_readable: Option<Doorbell>,
    ) -> Result<Watcher> {
        let sub = self.data_queue(capacity, on_readable);
        sub.id.as_ref().map_err(Clone::clone)?;
        Ok(Watcher(sub))
    }

    fn data_queue(&self, capacity: usize, bell: Option<Doorbell>) -> Subscription<VecDeque<u8>> {
        Subscription::new(self, capacity, bell, |event| match event {
            Event::Data(bytes, _, false) if !bytes.is_empty() => {
                Some(VecDeque::from(bytes.to_vec()))
            }
            _ => None,
        })
    }

    pub fn watch_state(&self) -> StateWatcher {
        self.open_state_watcher(0, None)
    }

    pub fn open_state_watcher(
        &self,
        capacity: usize,
        on_readable: Option<Doorbell>,
    ) -> StateWatcher {
        StateWatcher(Subscription::new(
            self,
            capacity,
            on_readable,
            |event| match event {
                Event::State(s) => Some(s),
                Event::End {
                    disconnected: true, ..
                } => Some(ConnectionState::Disconnected),
                _ => None,
            },
        ))
    }
}

struct Subscription<T> {
    queue: Arc<Queue<T>>,
    hub: WatchHub,
    id: Result<u64>,
}

impl<T: Send + 'static> Subscription<T> {
    fn new(
        hub: &WatchHub,
        capacity: usize,
        bell: Option<Doorbell>,
        convert: fn(Event<'_>) -> Option<T>,
    ) -> Self {
        let queue = Queue::new(capacity, bell);
        let target = queue.clone();
        let id = hub.0.add(move |event| {
            let item = convert(event);
            if let Event::End { error, .. } = event {
                target.update(item, Some(error.clone()));
            } else if item.is_some() {
                target.update(item, None);
            }
        });
        if let Err(error) = &id {
            // Registration failed before the caller received a handle.
            // Initialize the terminal result without invoking its doorbell.
            let mut items = lock(&queue.items);
            items.fifo.extend(convert(Event::End {
                error,
                disconnected: true,
            }));
            items.terminal = Some(error.clone());
        }
        Self {
            queue,
            hub: hub.clone(),
            id,
        }
    }
}

impl<T> Subscription<T> {
    fn close(&self) {
        if let Ok(id) = self.id {
            let _ = self.hub.unwatch(id);
        }
    }
}

impl<T> Drop for Subscription<T> {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct Watcher(Subscription<VecDeque<u8>>);
pub struct StateWatcher(Subscription<ConnectionState>);

impl Watcher {
    pub fn close(&self) {
        self.0.close();
    }

    pub fn try_read(&self, buf: &mut [u8]) -> Result<usize> {
        let mut items = lock(&self.0.queue.items);
        let mut written = 0;
        while written < buf.len() {
            let Some(front) = items.fifo.front_mut() else {
                break;
            };
            let n = front.len().min(buf.len() - written);
            for (dst, byte) in buf[written..].iter_mut().zip(front.drain(..n)) {
                *dst = byte;
            }
            written += n;
            if front.is_empty() {
                items.fifo.pop_front();
            }
        }
        if written == 0 && !buf.is_empty() {
            if let Some(err) = &items.terminal {
                return Err(err.clone());
            }
        }
        Ok(written)
    }
}

impl StateWatcher {
    pub fn close(&self) {
        self.0.close();
    }
    pub fn try_next(&self) -> Result<Option<ConnectionState>> {
        self.0.queue.try_next()
    }
}

pub struct DeviceWatcher {
    subscription: Subscription<ALLBlueDevice>,
    backend: Mutex<Option<Box<dyn DiscoveryBackend>>>,
}

impl DiscoverySink for Shared {
    fn push_device(&self, device: ALLBlueDevice) {
        self.publish(Event::Device(&device));
    }
    fn report_error(&self, error: Error) {
        self.close(&error);
    }
}

impl DeviceWatcher {
    pub fn open(
        capacity: usize,
        on_readable: Option<Doorbell>,
        start: impl FnOnce(Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>>,
    ) -> Result<Self> {
        let hub = WatchHub::default();
        let subscription = Subscription::new(&hub, capacity, on_readable, |event| match event {
            Event::Device(device) => Some(device.clone()),
            _ => None,
        });
        let backend = start(hub.0)?;
        Ok(Self {
            subscription,
            backend: Mutex::new(Some(backend)),
        })
    }
    pub fn try_next(&self) -> Result<Option<ALLBlueDevice>> {
        self.subscription.queue.try_next()
    }
    pub fn close(&self) {
        self.subscription.close();
        let backend = lock(&self.backend).take();
        if let Some(backend) = backend {
            backend.stop();
        }
    }
}

impl Drop for DeviceWatcher {
    fn drop(&mut self) {
        self.close();
    }
}

macro_rules! impl_consumers {
    ($watcher:ty, $sub:tt, $item:ty, $convert:expr) => {
        impl Iterator for $watcher {
            type Item = $item;
            fn next(&mut self) -> Option<Self::Item> {
                self.$sub.queue.next().map($convert)
            }
        }
        #[cfg(feature = "async")]
        impl futures_core::Stream for $watcher {
            type Item = $item;
            fn poll_next(
                self: std::pin::Pin<&mut Self>,
                cx: &mut std::task::Context<'_>,
            ) -> std::task::Poll<Option<Self::Item>> {
                self.$sub.queue.poll(cx).map(|item| item.map($convert))
            }
        }
    };
}

impl_consumers!(PacketWatcher, 0, Packet, std::convert::identity);
impl_consumers!(Watcher, 0, Vec<u8>, Vec::from);
impl_consumers!(StateWatcher, 0, ConnectionState, std::convert::identity);
impl_consumers!(
    DeviceWatcher,
    subscription,
    ALLBlueDevice,
    std::convert::identity
);
