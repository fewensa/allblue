use crate::{
    ALLBlueDevice, ConnectionState, DiscoveryBackend, DiscoverySink, Error, ErrorCode, Result,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

mod batch;
pub use batch::CallbackBatch;
mod callbacks;
mod packets;
pub use packets::{
    Packet, PacketCallback, PacketDetailCallback, PacketKind, PacketMetadata, PacketSource,
    PacketWatcher,
};

/// Queue capacity counts complete events. Zero selects the default of 256.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WatcherOptions {
    pub capacity: usize,
    pub overflow: crate::OverflowPolicy,
}

impl WatcherOptions {
    pub const fn broadcast(capacity: usize) -> Self {
        Self {
            capacity,
            overflow: crate::OverflowPolicy::DropOldest,
        }
    }

    /// The publisher delivers to broadcast queues first, then waits for space
    /// in each reliable queue in registration order before reading more input.
    pub const fn reliable(capacity: usize) -> Self {
        Self {
            capacity,
            overflow: crate::OverflowPolicy::Block,
        }
    }
}

const DEFAULT_CAPACITY: usize = 256;
type Doorbell = Box<dyn Fn() + Send + Sync>;
type DataCallback = Box<dyn Fn(&[u8]) + Send + Sync>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

mod queue;
use queue::Queue;

#[derive(Clone, Copy)]
enum Event<'a> {
    Data(&'a [u8], PacketMetadata),
    State(ConnectionState),
    Device(&'a ALLBlueDevice),
    End {
        error: &'a Error,
        disconnected: bool,
    },
}

type Dispatch = Box<dyn Fn(Event<'_>) + Send + Sync>;

struct Entry {
    block: bool,
    id: u64,
    active: AtomicBool,
    cancelled: AtomicBool,
    in_flight: AtomicUsize,
    dispatch: Dispatch,
}

#[derive(Default)]
struct Registry {
    entries: Arc<Vec<Arc<Entry>>>,
    last_id: u64,
    closed: Option<Error>,
}

#[derive(Default)]
struct Shared {
    active_watchers: AtomicUsize,
    registry: Mutex<Registry>,
    drain_cv: Condvar,
}

thread_local! {
    // Include outer invocations when a callback synchronously publishes again.
    static CURRENT_HUBS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

struct Invocation<'a> {
    hub: &'a Shared,
    entry: &'a Entry,
}

impl Drop for Invocation<'_> {
    fn drop(&mut self) {
        CURRENT_HUBS.with_borrow_mut(|stack| stack.pop());
        self.hub.release(self.entry);
    }
}

impl Shared {
    fn release(&self, entry: &Entry) {
        let mut reg = lock(&self.registry);
        if entry.in_flight.fetch_sub(1, Ordering::Relaxed) == 1
            && !entry.active.load(Ordering::Relaxed)
        {
            Arc::make_mut(&mut reg.entries).retain(|e| e.id != entry.id);
            self.drain_cv.notify_all();
        }
    }

    fn add(&self, block: bool, worker: bool, dispatch: Dispatch) -> Result<Arc<Entry>> {
        let mut reg = lock(&self.registry);
        if let Some(error) = &reg.closed {
            return Err(error.clone());
        }
        let id = reg
            .last_id
            .checked_add(1)
            .ok_or_else(|| Error::new(ErrorCode::Internal, "Watcher IDs exhausted"))?;
        reg.last_id = id;
        let entries = Arc::make_mut(&mut reg.entries);
        let index = if block {
            entries.len()
        } else {
            entries.partition_point(|entry| !entry.block)
        };
        let entry = Arc::new(Entry {
            block,
            id,
            dispatch,
            active: AtomicBool::new(true),
            cancelled: AtomicBool::new(false),
            in_flight: AtomicUsize::new(usize::from(worker)),
        });
        entries.insert(index, entry.clone());
        self.active_watchers.fetch_add(1, Ordering::Release);
        Ok(entry)
    }

    fn current(&self) -> bool {
        CURRENT_HUBS.with_borrow(|stack| stack.contains(&(self as *const Self as usize)))
    }

    fn enter<'a>(&'a self, entry: &'a Entry) -> Invocation<'a> {
        CURRENT_HUBS.with_borrow_mut(|stack| stack.push(self as *const Self as usize));
        Invocation { hub: self, entry }
    }

    fn reserve(&self, entry: &Entry) -> bool {
        let reg = lock(&self.registry);
        if reg.closed.is_some() || !entry.active.load(Ordering::Relaxed) {
            return false;
        }
        entry.in_flight.fetch_add(1, Ordering::Relaxed);
        true
    }

    fn invoke(&self, entry: &Entry, event: Event<'_>) {
        let _invocation = self.enter(entry);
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
            if self.reserve(entry) {
                self.invoke(entry, event);
            }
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
        entry.cancelled.store(true, Ordering::Release);
        self.finish(&entry, &Error::disconnected(), false);
        if !self.current() {
            self.drain(&entry);
        }
        Ok(())
    }

    fn close(&self, error: &Error) {
        let entries = {
            let mut reg = lock(&self.registry);
            reg.closed.get_or_insert_with(|| error.clone());
            reg.entries.clone()
        };
        for entry in entries.iter() {
            self.finish(entry, error, true);
        }
        // Two callbacks can both close this hub. Only external callers can
        // wait for the entire snapshot without forming a cycle.
        if !self.current() {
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
        self.publish_packet(bytes, PacketMetadata::default());
    }

    pub fn push_state(&self, state: ConnectionState) {
        if state == ConnectionState::Disconnected {
            self.close();
        } else {
            self.0.publish(Event::State(state));
        }
    }

    pub(crate) fn finish(&self, error: &Error) {
        self.0.close(error);
    }
    pub fn close(&self) {
        self.0.close(&Error::disconnected());
    }
    pub fn unwatch(&self, id: u64) -> Result<()> {
        self.0.unwatch(id)
    }

    pub fn watch_with_callback(&self, cb: DataCallback) -> Result<u64> {
        self.watch_packet_details(
            Box::new(move |bytes, meta| {
                if meta.kind == PacketKind::Data && !bytes.is_empty() {
                    cb(bytes);
                }
            }),
            None,
        )
    }

    pub fn watch_state_with_callback(
        &self,
        cb: Box<dyn Fn(ConnectionState) + Send + Sync>,
    ) -> Result<u64> {
        self.0
            .add(
                false,
                false,
                Box::new(move |event| match event {
                    Event::State(state) => cb(state),
                    Event::End {
                        disconnected: true, ..
                    } => cb(ConnectionState::Disconnected),
                    _ => {}
                }),
            )
            .map(|entry| entry.id)
    }

    pub fn watch(&self) -> Watcher {
        self.watch_bytes_with_options(WatcherOptions::default())
    }

    pub fn watch_bytes(&self) -> Watcher {
        self.watch()
    }

    pub fn watch_bytes_with_options(&self, options: WatcherOptions) -> Watcher {
        Watcher(self.data_queue(options, None))
    }

    /// Capacity is measured in chunks. Zero selects 256 chunks. A full
    /// queue evicts its oldest chunk without blocking the producer.
    pub fn open_doorbell_watcher(
        &self,
        capacity: usize,
        on_readable: Option<Doorbell>,
    ) -> Result<Watcher> {
        let sub = self.data_queue(WatcherOptions::broadcast(capacity), on_readable);
        sub.id.as_ref().map_err(Clone::clone)?;
        Ok(Watcher(sub))
    }

    fn data_queue(
        &self,
        options: WatcherOptions,
        bell: Option<Doorbell>,
    ) -> Subscription<packets::Frame> {
        Subscription::new(self, options, bell, |event| match event {
            Event::Data(bytes, meta) if meta.kind == PacketKind::Data && !bytes.is_empty() => {
                Some(packets::Frame::new(bytes, meta))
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
            WatcherOptions::broadcast(capacity),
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

// Share the doorbell worker across typed subscriptions.
#[inline(never)]
fn register_doorbell(
    hub: &WatchHub,
    block: bool,
    bell: Doorbell,
    update: Box<dyn Fn(Event<'_>) -> bool + Send + Sync>,
) -> Result<u64> {
    hub.worker(
        block,
        Box::new(move |event| {
            update(event).then(|| packets::Frame::new(&[], PacketMetadata::default()))
        }),
        Box::new(move |_, _| bell()),
        None,
    )
}

struct Subscription<T> {
    queue: Arc<Queue<T>>,
    hub: WatchHub,
    id: Result<u64>,
}

impl<T: Send + 'static> Subscription<T> {
    fn new(
        hub: &WatchHub,
        options: WatcherOptions,
        bell: Option<Doorbell>,
        convert: fn(Event<'_>) -> Option<T>,
    ) -> Self {
        let queue = Queue::new(options);
        let target = queue.clone();
        let update = move |event: Event<'_>| {
            let item = convert(event);
            match event {
                Event::End { error, .. } => target.update(item, Some(error.clone())),
                _ if item.is_some() => target.update(item, None),
                _ => false,
            }
        };
        let id = if let Some(bell) = bell {
            register_doorbell(hub, queue.block, bell, Box::new(update))
        } else {
            hub.0
                .add(
                    queue.block,
                    false,
                    Box::new(move |event| {
                        update(event);
                    }),
                )
                .map(|entry| entry.id)
        };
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

pub struct Watcher(Subscription<packets::Frame>);
pub struct StateWatcher(Subscription<ConnectionState>);

impl Watcher {
    /// Number of chunks evicted or rejected because this queue was full.
    pub fn dropped(&self) -> u64 {
        lock(&self.0.queue.items).dropped
    }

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
            let remaining = &front.bytes[front.offset..];
            let n = remaining.len().min(buf.len() - written);
            buf[written..written + n].copy_from_slice(&remaining[..n]);
            written += n;
            front.offset += n;
            if front.offset == front.bytes.len() {
                items.fifo.pop_front();
            }
        }
        if written > 0 && self.0.queue.block {
            self.0.queue.changed.notify_all();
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
    fn complete(&self) {
        self.close(&Error::disconnected());
    }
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
        let subscription = Subscription::new(
            &hub,
            WatcherOptions::broadcast(capacity),
            on_readable,
            |event| match event {
                Event::Device(device) => Some(device.clone()),
                _ => None,
            },
        );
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

impl_consumers!(PacketWatcher, 0, Packet, packets::Frame::into_packet);
impl_consumers!(Watcher, 0, Vec<u8>, packets::Frame::into_bytes);
impl_consumers!(StateWatcher, 0, ConnectionState, std::convert::identity);
impl_consumers!(
    DeviceWatcher,
    subscription,
    ALLBlueDevice,
    std::convert::identity
);
