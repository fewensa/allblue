use crate::{
    next_chunk, AtomicStateCell, ConnectionState, CustomFlowConfig, Error, ErrorCode, FlowGate,
    InboundSink, OverflowPolicy, RawDriver, Result, RingBuffer, StateWatcher, WatchHub, Watcher,
    WriteMode,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError, Weak};
use std::thread::{self, ThreadId};
use std::time::Duration;

#[derive(Clone)]
pub struct ChannelConfig {
    pub ring_capacity: usize,
    pub overflow_policy: OverflowPolicy,
    pub write_mode: WriteMode,
    pub override_chunk_size: Option<usize>,
    pub ivt_fallback_on_credit_timeout: bool,
    pub ivt_initial_credits: u32,
    pub ivt_initial_mtu: Option<usize>,
    pub custom_flow: Option<CustomFlowConfig>,
    pub write_stall_timeout: Option<Duration>,
}

impl ChannelConfig {
    pub fn with_ivt_fallback_on_credit_timeout(mut self, enabled: bool) -> Self {
        self.ivt_fallback_on_credit_timeout = enabled;
        self
    }
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            ring_capacity: crate::DEFAULT_RING_CAPACITY,
            overflow_policy: OverflowPolicy::DropOldest,
            write_mode: WriteMode::Chunked,
            override_chunk_size: None,
            ivt_fallback_on_credit_timeout: false,
            ivt_initial_credits: 0,
            ivt_initial_mtu: None,
            custom_flow: None,
            write_stall_timeout: None,
        }
    }
}

// Ownership spans one message. The mutex only protects admission, so a driver
// can synchronously publish a callback which writes on the same thread.
#[derive(Default)]
struct WriteGate {
    owner: Mutex<Option<ThreadId>>,
    changed: Condvar,
}

struct WriteTurn<'a>(Option<&'a WriteGate>);

impl Drop for WriteTurn<'_> {
    fn drop(&mut self) {
        if let Some(gate) = self.0 {
            *gate.owner.lock().unwrap_or_else(PoisonError::into_inner) = None;
            gate.changed.notify_all();
        }
    }
}

impl WriteGate {
    fn enter(&self, state: &AtomicStateCell) -> Result<WriteTurn<'_>> {
        let id = thread::current().id();
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if matches!(
                state.load(),
                ConnectionState::Disconnecting | ConnectionState::Disconnected
            ) {
                return Err(Error::disconnected());
            }
            match *owner {
                Some(active) if active == id => return Ok(WriteTurn(None)),
                None => {
                    *owner = Some(id);
                    return Ok(WriteTurn(Some(self)));
                }
                _ => {
                    owner = self
                        .changed
                        .wait(owner)
                        .unwrap_or_else(PoisonError::into_inner)
                }
            }
        }
    }

    fn wake(&self) {
        // Pair the state transition with the check-and-wait in enter.
        let _owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        self.changed.notify_all();
    }
}

pub(crate) struct ChannelShared {
    state: AtomicStateCell,
    driver: OnceLock<Box<dyn RawDriver>>,
    driver_closed: AtomicBool,
    write_gate: WriteGate,
    flow: FlowGate,
    ring: RingBuffer,
    hub: WatchHub,
    config: ChannelConfig,
    #[cfg(feature = "async")]
    pub(crate) readers: crate::async_adapter::ReadWaiters,
}

impl ChannelShared {
    fn set_state(&self, next: ConnectionState) {
        if next == ConnectionState::Disconnected {
            // Some drivers report the terminal state again from their close hook.
            if self.state.load() != ConnectionState::Disconnected {
                let _ = self.close();
            }
        } else if self.state.transition(next) {
            self.hub.push_state(next);
        }
    }

    pub(crate) fn close(&self) -> Result<()> {
        self.state.transition(ConnectionState::Disconnected);
        self.ring.close();
        self.flow.disconnect();
        self.write_gate.wake();
        #[cfg(feature = "async")]
        self.readers.wake();
        self.hub.close();
        if let Some(driver) = self.driver.get() {
            if !self.driver_closed.swap(true, Ordering::AcqRel) {
                return driver.close();
            }
        }
        Ok(())
    }

    fn push_packet(&self, bytes: &[u8], source: Option<crate::PacketSource>) {
        self.hub.push_packet(bytes, source);
        #[cfg(feature = "async")]
        if self.config.overflow_policy == OverflowPolicy::Block {
            // Publish progress to async readers before waiting for more space.
            // Every piece fits in an empty ring, even at minimum capacity.
            for piece in bytes.chunks(1024) {
                if self.ring.push(piece).is_err() {
                    break;
                }
                self.readers.wake();
            }
            return;
        }
        let _ = self.ring.push(bytes);
        #[cfg(feature = "async")]
        self.readers.wake();
    }

    pub(crate) fn write(&self, mut data: &[u8], mode: WriteMode) -> Result<()> {
        let _turn = self.write_gate.enter(&self.state)?;
        let driver = self.driver.get().ok_or_else(Error::disconnected)?;
        let mut written = 0;
        let mut mode = mode.resolve(self.config.write_mode);
        if mode == WriteMode::SinglePacket {
            next_chunk(data, mode, driver.max_packet_size(), None, None)?;
        } else if data.is_empty() {
            return Ok(());
        }
        loop {
            // Clear first so a ready notification racing the sample is retained.
            self.flow.set_write_ready(false);
            if driver.is_write_ready() {
                self.flow.set_write_ready(true);
            }
            let permit = self
                .flow
                .reserve_write(
                    mode,
                    self.config.write_stall_timeout,
                    self.config.ivt_fallback_on_credit_timeout,
                )
                .map_err(|e| e.with_bytes_written(written))?;
            mode = permit.mode();
            let chunk = next_chunk(
                data,
                mode,
                driver.max_packet_size(),
                self.config.override_chunk_size,
                permit.peer_mtu(),
            )
            .map_err(|e| e.with_bytes_written(written))?;
            let n = permit.write_packet(driver.as_ref(), chunk).map_err(|e| {
                let progress = written + e.bytes_written().min(chunk.len());
                e.with_bytes_written(progress)
            })?;
            if n <= chunk.len() {
                written += n;
            }
            if n == data.len() && n == chunk.len() {
                return Ok(());
            }
            if n == 0 || n > chunk.len() || mode == WriteMode::SinglePacket {
                return Err(Error::new(ErrorCode::Io, "Invalid driver write length")
                    .with_bytes_written(written));
            }
            data = &data[n..];
        }
    }
}

struct WeakChannelSink(Weak<ChannelShared>);

impl InboundSink for WeakChannelSink {
    fn push_data(&self, bytes: &[u8]) {
        if let Some(shared) = self.0.upgrade() {
            shared.push_packet(bytes, None);
        }
    }
    fn push_packet(&self, bytes: &[u8], source: crate::PacketSource) {
        if let Some(shared) = self.0.upgrade() {
            shared.push_packet(bytes, Some(source));
        }
    }
    fn push_flow_control(&self, bytes: &[u8]) {
        if let Some(shared) = self.0.upgrade() {
            shared.flow.on_flow_frame(bytes);
        }
    }
    fn push_flow_packet(&self, bytes: &[u8], source: crate::PacketSource) {
        if let Some(shared) = self.0.upgrade() {
            shared.flow.on_flow_frame(bytes);
            shared.hub.push_flow_packet(bytes, source);
        }
    }
    fn notify_write_ready(&self) {
        if let Some(shared) = self.0.upgrade() {
            shared.flow.set_write_ready(true);
        }
    }
    fn notify_state_changed(&self, state: ConnectionState) {
        if let Some(shared) = self.0.upgrade() {
            shared.set_state(state);
        }
    }
    fn report_error(&self, err: Error) {
        if matches!(
            err.code(),
            ErrorCode::Io | ErrorCode::Disconnected | ErrorCode::Internal
        ) {
            self.notify_state_changed(ConnectionState::Disconnected);
        }
    }
}

/// The last channel handle closes even if a driver callback is still using the sink.
struct ChannelOwner {
    shared: Arc<ChannelShared>,
}

impl Drop for ChannelOwner {
    fn drop(&mut self) {
        let _ = self.shared.close();
    }
}

#[derive(Clone)]
pub struct Channel(Arc<ChannelOwner>);

type DataCallback = Box<dyn Fn(&[u8]) + Send + Sync>;
type Doorbell = Box<dyn Fn() + Send + Sync>;

impl Channel {
    pub fn open_with<F>(config: ChannelConfig, factory: F) -> Result<Self>
    where
        F: FnOnce(Arc<dyn InboundSink>) -> Result<Box<dyn RawDriver>>,
    {
        let channel = Self::connecting(config);
        let sink = WeakChannelSink(Arc::downgrade(channel.shared()));
        let driver = factory(Arc::new(sink))?;
        channel.install(driver)?;
        Ok(channel)
    }

    fn connecting(mut config: ChannelConfig) -> Self {
        let flow = FlowGate::new(false, config.ivt_initial_credits, config.ivt_initial_mtu);
        flow.set_custom_flow(config.custom_flow.take());
        let shared = Arc::new(ChannelShared {
            state: AtomicStateCell::new(ConnectionState::Connecting),
            driver: OnceLock::new(),
            driver_closed: AtomicBool::new(false),
            write_gate: WriteGate::default(),
            flow,
            ring: RingBuffer::new(config.ring_capacity, config.overflow_policy),
            hub: WatchHub::default(),
            config,
            #[cfg(feature = "async")]
            readers: Default::default(),
        });
        Self(Arc::new(ChannelOwner { shared }))
    }

    fn install(&self, driver: Box<dyn RawDriver>) -> Result<()> {
        let shared = self.shared();
        shared
            .driver
            .set(driver)
            .map_err(|_| Error::new(ErrorCode::Internal, "Driver already installed"))?;
        shared.set_state(ConnectionState::Connected);
        if self.state() != ConnectionState::Connected {
            return Err(Error::disconnected());
        }
        Ok(())
    }

    pub(crate) fn shared(&self) -> &Arc<ChannelShared> {
        &self.0.shared
    }

    pub fn state(&self) -> ConnectionState {
        self.shared().state.load()
    }

    pub fn max_packet_size(&self) -> usize {
        self.shared()
            .driver
            .get()
            .map_or(0, |d| d.max_packet_size())
    }

    pub fn driver_as<T: 'static>(&self) -> Option<&T> {
        self.shared().driver.get()?.as_any().downcast_ref()
    }

    pub fn write(&self, data: &[u8], mode: WriteMode) -> Result<()> {
        self.shared().write(data, mode)
    }

    pub fn write_report(&self, data: &[u8], mode: WriteMode) -> Result<usize> {
        self.write(data, mode).map(|()| data.len())
    }

    pub fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> Result<usize> {
        self.shared().ring.read(buf, timeout)
    }

    pub fn read_exact(&self, buf: &mut [u8], timeout: Duration) -> Result<()> {
        self.shared().ring.read_exact(buf, timeout)
    }

    pub fn try_read(&self, buf: &mut [u8]) -> Result<usize> {
        self.shared().ring.try_read(buf)
    }

    pub fn clear_read_buffer(&self) {
        self.shared().ring.clear();
    }

    pub fn dropped_inbound_bytes(&self) -> u64 {
        self.shared().ring.dropped_inbound_bytes()
    }

    pub fn watch(&self) -> Watcher {
        self.shared().hub.watch()
    }
    /// Includes source-tagged BLE flow-control notifications (such as FF03).
    /// The byte stream and byte watchers receive only application data.
    pub fn watch_packets(&self) -> crate::PacketWatcher {
        self.shared().hub.watch_packets()
    }

    pub fn watch_packets_with_callback(&self, callback: crate::PacketCallback) -> Result<u64> {
        self.shared().hub.watch_packets_with_callback(callback)
    }

    pub fn watch_state(&self) -> StateWatcher {
        self.shared().hub.watch_state()
    }

    pub fn set_custom_flow(&self, config: Option<CustomFlowConfig>) -> Result<()> {
        if self.state() == ConnectionState::Disconnected {
            return Err(Error::disconnected());
        }
        self.shared().flow.set_custom_flow(config);
        Ok(())
    }

    pub fn close(&self) -> Result<()> {
        self.shared().close()
    }

    pub fn watch_with_callback(&self, callback: DataCallback) -> Result<u64> {
        self.shared().hub.watch_with_callback(callback)
    }
    pub fn watch_state_with_callback(
        &self,
        callback: Box<dyn Fn(ConnectionState) + Send + Sync>,
    ) -> Result<u64> {
        self.shared().hub.watch_state_with_callback(callback)
    }
    pub fn unwatch(&self, id: u64) -> Result<()> {
        self.shared().hub.unwatch(id)
    }
    pub fn open_doorbell_watcher(
        &self,
        capacity: usize,
        bell: Option<Doorbell>,
    ) -> Result<Watcher> {
        self.shared().hub.open_doorbell_watcher(capacity, bell)
    }
    pub fn open_state_watcher(&self, capacity: usize, bell: Option<Doorbell>) -> StateWatcher {
        self.shared().hub.open_state_watcher(capacity, bell)
    }
}
