use crate::{
    next_chunk, AtomicStateCell, ConnectionState, CustomFlowConfig, DisconnectKind,
    DisconnectReason, Error, ErrorCode, FlowGate, InboundSink, OverflowPolicy, RawDriver, Result,
    RingBuffer, StateWatcher, WatchHub, Watcher, WriteControl, WriteMode,
};
use crate::{TrackedPacketWriter, WriteCancellation, WriteCapabilities, WriteReport};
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
    pub inter_chunk_delay: Duration,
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
            overflow_policy: OverflowPolicy::TransportDefault,
            write_mode: WriteMode::Chunked,
            override_chunk_size: None,
            ivt_fallback_on_credit_timeout: false,
            ivt_initial_credits: 0,
            ivt_initial_mtu: None,
            custom_flow: None,
            inter_chunk_delay: Duration::ZERO,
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
    fn enter(
        &self,
        state: &AtomicStateCell,
        control: Option<&WriteControl>,
        cancellation: &WriteCancellation,
    ) -> Result<WriteTurn<'_>> {
        let id = thread::current().id();
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if matches!(
                state.load(),
                ConnectionState::Disconnecting | ConnectionState::Disconnected
            ) {
                return Err(Error::disconnected());
            }
            cancellation.check()?;
            if let Some(control) = control {
                control.check()?;
            }
            match *owner {
                Some(active) if active == id => return Ok(WriteTurn(None)),
                None => {
                    *owner = Some(id);
                    return Ok(WriteTurn(Some(self)));
                }
                _ => {
                    owner = if let Some(control) = control {
                        self.changed
                            .wait_timeout(owner, control.wait_slice())
                            .unwrap_or_else(PoisonError::into_inner)
                            .0
                    } else {
                        self.changed
                            .wait(owner)
                            .unwrap_or_else(PoisonError::into_inner)
                    };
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

struct Terminal {
    reason: DisconnectReason,
    // Preserve the driver's existing read/watch completion contract. Only
    // report_terminal_error propagates the diagnostic to pending I/O.
    io_error: Option<Error>,
}

pub(crate) struct ChannelShared {
    state: AtomicStateCell,
    driver: OnceLock<Box<dyn RawDriver>>,
    reliable_stream: bool,
    terminal: OnceLock<Terminal>,
    driver_closed: AtomicBool,
    write_gate: WriteGate,
    write_cancellation: Mutex<WriteCancellation>,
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
                let _ = self.disconnect(DisconnectReason::new(DisconnectKind::Unknown), None);
            }
        } else if self.state.transition(next) {
            self.hub.push_state(next);
        }
    }

    pub(crate) fn close(&self) -> Result<()> {
        self.disconnect(DisconnectReason::new(DisconnectKind::LocalClose), None)
    }

    fn disconnect(&self, reason: DisconnectReason, io_error: Option<Error>) -> Result<()> {
        let terminal = self.terminal.get_or_init(|| Terminal { reason, io_error });
        self.state.transition(ConnectionState::Disconnected);
        self.ring.close();
        self.flow.disconnect();
        self.write_gate.wake();
        #[cfg(feature = "async")]
        self.readers.wake();
        self.hub
            .finish(terminal.io_error.as_ref().unwrap_or(&Error::disconnected()));
        if let Some(driver) = self.driver.get() {
            if !self.driver_closed.swap(true, Ordering::AcqRel) {
                return driver.close();
            }
        }
        Ok(())
    }

    fn push_packet(&self, bytes: &[u8], meta: crate::PacketMetadata) {
        if self.reliable_stream && !self.ring.wait_for_consumer() {
            return;
        }
        self.hub.publish_packet(bytes, meta);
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

    pub(crate) fn write_ticket(&self) -> WriteCancellation {
        self.write_cancellation
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn cancel_writes(&self) {
        let mut current = self
            .write_cancellation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        current.cancel();
        *current = WriteCancellation::default();
        drop(current);
        self.write_gate.wake();
        self.flow.wake_writes();
    }

    pub(crate) fn tracked_write(
        &self,
        data: &[u8],
        mode: WriteMode,
        cancellation: WriteCancellation,
        submitted: Option<&(dyn Fn() + Sync)>,
    ) -> WriteReport {
        self.perform_write(data, mode, cancellation, None, None, submitted)
    }

    pub(crate) fn perform_write(
        &self,
        data: &[u8],
        mode: WriteMode,
        cancellation: WriteCancellation,
        bounded: Option<(&WriteControl, usize)>,
        send: Option<PacketOverride<'_>>,
        submitted: Option<&(dyn Fn() + Sync)>,
    ) -> WriteReport {
        let capabilities = match send {
            Some(PacketOverride::Tracked(caps, _)) => caps,
            _ => self
                .driver
                .get()
                .map(|d| d.write_capabilities())
                .unwrap_or_default(),
        };
        let mut report = WriteReport::new(data.len(), capabilities);
        let result = self.write_packets(
            data,
            mode,
            &cancellation,
            bounded,
            send,
            submitted,
            &mut report,
        );
        report.finish(result)
    }

    #[allow(clippy::too_many_arguments)]
    fn write_packets(
        &self,
        mut data: &[u8],
        mode: WriteMode,
        cancellation: &WriteCancellation,
        bounded: Option<(&WriteControl, usize)>,
        send: Option<PacketOverride<'_>>,
        on_submitted: Option<&(dyn Fn() + Sync)>,
        report: &mut WriteReport,
    ) -> Result<()> {
        let control = bounded.map(|(control, _)| control);
        let _turn = self.write_gate.enter(&self.state, control, cancellation)?;
        let driver = self.driver.get().ok_or_else(Error::disconnected)?;
        let packet_size = || bounded.map_or_else(|| driver.max_packet_size(), |(_, max)| max);
        let total = data.len();
        let whole_submitted = AtomicBool::new(false);
        let mut written = 0;
        let mut mode = mode.resolve(self.config.write_mode);
        if driver.write_capabilities().datagram {
            mode = WriteMode::SinglePacket;
        }
        if mode == WriteMode::SinglePacket {
            next_chunk(data, mode, packet_size(), None, None)?;
        } else if data.is_empty() {
            return Ok(());
        }
        loop {
            if control.is_none() {
                // Clear first so a ready notification racing the sample is retained.
                self.flow.set_write_ready(false);
                if driver.is_write_ready() {
                    self.flow.set_write_ready(true);
                }
            }
            let permit = self
                .flow
                .reserve_write(
                    mode,
                    self.config.write_stall_timeout,
                    self.config.ivt_fallback_on_credit_timeout,
                    control,
                    Some(cancellation),
                )
                .map_err(|e| e.with_bytes_written(written))?;
            mode = permit.mode();
            let chunk = next_chunk(
                data,
                mode,
                packet_size(),
                self.config.override_chunk_size,
                permit.peer_mtu(),
            )
            .map_err(|e| e.with_bytes_written(written))?;
            cancellation
                .check()
                .map_err(|e| e.with_bytes_written(written))?;
            let packet_submitted = AtomicBool::new(false);
            let notify = || {
                packet_submitted.store(true, Ordering::Release);
                if chunk.len() == data.len() && !whole_submitted.swap(true, Ordering::AcqRel) {
                    if let Some(callback) = on_submitted {
                        callback();
                    }
                }
            };
            let result = match send {
                Some(PacketOverride::Plain(send)) => send(driver.as_ref(), chunk),
                Some(PacketOverride::Tracked(_, send)) => send(chunk, cancellation, &notify),
                None => driver.write_packet_tracked(chunk, cancellation, &notify),
            };
            let was_submitted = packet_submitted.load(Ordering::Acquire);
            let result = result.map_err(|e| {
                if was_submitted {
                    e.with_delivery_unknown()
                } else {
                    e
                }
            });
            let n = permit.finish(result).map_err(|e| {
                let prefix = e.bytes_written().min(chunk.len());
                report.confirmed_bytes = written + prefix;
                if was_submitted || e.delivery_unknown() || !report.observes_submission {
                    // Without a witnessed submission the failed packet may have
                    // reached the host. Only later packets are certainly unsent.
                    report.submitted_unknown_bytes = was_submitted.then_some(chunk.len() - prefix);
                    report.unsubmitted_bytes = data.len() - chunk.len();
                } else {
                    report.unsubmitted_bytes = data.len() - prefix;
                }
                e.with_bytes_written(report.confirmed_bytes)
            })?;
            if n <= chunk.len() {
                written += n;
                report.confirmed_bytes = written;
                report.unsubmitted_bytes = total - written;
            }
            cancellation
                .check()
                .map_err(|e| e.with_bytes_written(written))?;
            if n == data.len() && n == chunk.len() {
                return Ok(());
            }
            if n == 0 || n > chunk.len() || mode == WriteMode::SinglePacket {
                return Err(Error::new(ErrorCode::Io, "Invalid driver write length")
                    .with_bytes_written(written));
            }
            data = &data[n..];
            if !self.config.inter_chunk_delay.is_zero() {
                self.flow
                    .wait_between_chunks(self.config.inter_chunk_delay, control, cancellation)
                    .map_err(|e| e.with_bytes_written(written))?;
            }
        }
    }
}

struct WeakChannelSink(Weak<ChannelShared>);

impl InboundSink for WeakChannelSink {
    fn push_data(&self, bytes: &[u8]) {
        if let Some(shared) = self.0.upgrade() {
            shared.push_packet(bytes, Default::default());
        }
    }
    fn push_packet(&self, bytes: &[u8], source: crate::PacketSource) {
        if let Some(shared) = self.0.upgrade() {
            shared.push_packet(
                bytes,
                crate::PacketMetadata {
                    source: Some(source),
                    ..Default::default()
                },
            );
        }
    }
    fn push_datagram(&self, bytes: &[u8], remote: std::net::SocketAddr) {
        if let Some(shared) = self.0.upgrade() {
            shared.push_packet(
                bytes,
                crate::PacketMetadata {
                    remote: Some(remote),
                    ..Default::default()
                },
            );
        }
    }
    fn push_flow_control(&self, bytes: &[u8]) {
        if let Some(shared) = self.0.upgrade() {
            shared.flow.on_flow_frame(bytes);
            shared.hub.publish_packet(
                bytes,
                crate::PacketMetadata {
                    kind: crate::PacketKind::FlowControl,
                    ..Default::default()
                },
            );
        }
    }
    fn push_flow_packet(&self, bytes: &[u8], source: crate::PacketSource) {
        if let Some(shared) = self.0.upgrade() {
            shared.flow.on_flow_frame(bytes);
            shared.hub.publish_packet(
                bytes,
                crate::PacketMetadata {
                    kind: crate::PacketKind::FlowControl,
                    source: Some(source),
                    remote: None,
                },
            );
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
            self.disconnect(DisconnectReason::from_error(err));
        }
    }
    fn report_terminal_error(&self, err: Error) {
        if let Some(shared) = self.0.upgrade() {
            let _ = shared.disconnect(DisconnectReason::from_error(err.clone()), Some(err));
        }
    }

    fn disconnect(&self, reason: DisconnectReason) {
        if let Some(shared) = self.0.upgrade() {
            let _ = shared.disconnect(reason, None);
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

#[derive(Clone, Copy)]
pub(crate) enum PacketOverride<'a> {
    Plain(&'a PacketWriter<'a>),
    Tracked(WriteCapabilities, &'a TrackedPacketWriter<'a>),
}

type PacketWriter<'a> = dyn Fn(&dyn RawDriver, &[u8]) -> Result<usize> + 'a;
type DataCallback = Box<dyn Fn(&[u8]) + Send + Sync>;
type Doorbell = Box<dyn Fn() + Send + Sync>;

impl Channel {
    pub fn open_with<F>(config: ChannelConfig, factory: F) -> Result<Self>
    where
        F: FnOnce(Arc<dyn InboundSink>) -> Result<Box<dyn RawDriver>>,
    {
        Self::open_inner(config, false, factory)
    }
    /// Open a byte-stream transport. Buffer the first read in its producer until
    /// a pull reader or subscriber is ready, then apply bounded backpressure.
    pub fn open_stream_with<F>(config: ChannelConfig, factory: F) -> Result<Self>
    where
        F: FnOnce(Arc<dyn InboundSink>) -> Result<Box<dyn RawDriver>>,
    {
        let reliable = config.overflow_policy == OverflowPolicy::Block;
        Self::open_inner(config, reliable, factory)
    }
    fn open_inner<F>(config: ChannelConfig, reliable_stream: bool, factory: F) -> Result<Self>
    where
        F: FnOnce(Arc<dyn InboundSink>) -> Result<Box<dyn RawDriver>>,
    {
        let channel = Self::connecting(config, reliable_stream);
        let sink = WeakChannelSink(Arc::downgrade(channel.shared()));
        let driver = factory(Arc::new(sink))?;
        channel.install(driver)?;
        Ok(channel)
    }

    fn connecting(mut config: ChannelConfig, reliable_stream: bool) -> Self {
        let flow = FlowGate::new(false, config.ivt_initial_credits, config.ivt_initial_mtu);
        flow.set_custom_flow(config.custom_flow.take());
        let shared = Arc::new(ChannelShared {
            state: AtomicStateCell::new(ConnectionState::Connecting),
            driver: OnceLock::new(),
            reliable_stream,
            terminal: OnceLock::new(),
            driver_closed: AtomicBool::new(false),
            write_gate: WriteGate::default(),
            write_cancellation: Mutex::default(),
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

    pub fn write_limits(&self) -> (Option<usize>, Option<usize>) {
        (
            self.shared().flow.ivt_peer_limit(),
            self.shared().config.override_chunk_size,
        )
    }

    pub fn max_packet_size(&self) -> usize {
        self.shared()
            .driver
            .get()
            .map_or(0, |d| d.max_packet_size())
    }

    pub(crate) fn ble_capability(&self) -> Option<&dyn crate::RawBleCapability> {
        self.shared().driver.get()?.ble_capability()
    }

    pub fn driver_as<T: 'static>(&self) -> Option<&T> {
        self.shared().driver.get()?.as_any().downcast_ref()
    }

    pub fn write(&self, data: &[u8], mode: WriteMode) -> Result<()> {
        self.write_report_with(data, mode, None)
            .error
            .map_or(Ok(()), Err)
    }

    /// Serialize and pace a message using a transport-specific packet operation.
    pub fn write_using(&self, data: &[u8], mode: WriteMode, send: &PacketWriter<'_>) -> Result<()> {
        self.shared()
            .perform_write(
                data,
                mode,
                self.shared().write_ticket(),
                None,
                Some(PacketOverride::Plain(send)),
                None,
            )
            .error
            .map_or(Ok(()), Err)
    }

    /// Serialize and pace a message with an operation deadline and cancellation.
    /// The packet writer handles native readiness and enforces the same control
    /// up to completion. Supply the packet limit without blocking on a native queue.
    pub fn write_using_with_control(
        &self,
        data: &[u8],
        mode: WriteMode,
        control: &WriteControl,
        packet_size: usize,
        send: &PacketWriter<'_>,
    ) -> Result<()> {
        self.shared()
            .perform_write(
                data,
                mode,
                self.shared().write_ticket(),
                Some((control, packet_size)),
                Some(PacketOverride::Plain(send)),
                None,
            )
            .error
            .map_or(Ok(()), Err)
    }

    pub fn write_report_with(
        &self,
        data: &[u8],
        mode: WriteMode,
        on_submitted: Option<&(dyn Fn() + Sync)>,
    ) -> WriteReport {
        self.shared()
            .tracked_write(data, mode, self.shared().write_ticket(), on_submitted)
    }

    pub fn cancel_writes(&self) {
        self.shared().cancel_writes();
    }

    pub fn write_report(&self, data: &[u8], mode: WriteMode) -> Result<usize> {
        self.write(data, mode).map(|()| data.len())
    }

    pub fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> Result<usize> {
        self.shared()
            .ring
            .read(buf, timeout)
            .map_err(|e| self.read_error(e))
    }

    pub fn read_exact(&self, buf: &mut [u8], timeout: Duration) -> Result<()> {
        self.shared()
            .ring
            .read_exact(buf, timeout)
            .map_err(|e| self.read_error(e))
    }

    pub fn try_read(&self, buf: &mut [u8]) -> Result<usize> {
        self.shared()
            .ring
            .try_read(buf)
            .map_err(|e| self.read_error(e))
    }

    pub fn clear_read_buffer(&self) {
        self.shared().ring.clear();
    }

    pub fn dropped_inbound_bytes(&self) -> u64 {
        self.shared().ring.dropped_inbound_bytes()
    }

    fn subscribed<T>(&self, watcher: T) -> T {
        if self.shared().config.overflow_policy == OverflowPolicy::Block {
            self.shared().ring.subscribe();
        }
        watcher
    }

    pub fn watch(&self) -> Watcher {
        self.subscribed(self.shared().hub.watch())
    }
    pub fn watch_bytes(&self) -> crate::Watcher {
        self.watch()
    }
    pub fn watch_bytes_with_options(&self, options: crate::WatcherOptions) -> crate::Watcher {
        self.subscribed(self.shared().hub.watch_bytes_with_options(options))
    }
    pub fn watch_packets_with_options(
        &self,
        options: crate::WatcherOptions,
    ) -> crate::PacketWatcher {
        self.subscribed(self.shared().hub.watch_packets_with_options(options))
    }
    /// Includes source-tagged BLE flow-control notifications (such as FF03).
    /// The byte stream and byte watchers receive only application data.
    pub fn watch_packets(&self) -> crate::PacketWatcher {
        self.subscribed(self.shared().hub.watch_packets())
    }

    pub fn watch_packets_with_callback(&self, callback: crate::PacketCallback) -> Result<u64> {
        self.watch_packet_details(Box::new(move |bytes, meta| {
            if meta.kind == crate::PacketKind::Data {
                callback(bytes, meta.source);
            }
        }))
    }

    pub fn watch_packet_details(&self, callback: crate::PacketDetailCallback) -> Result<u64> {
        self.shared()
            .hub
            .watch_packet_details(callback)
            .map(|w| self.subscribed(w))
    }
    pub fn disconnect_reason(&self) -> Option<DisconnectReason> {
        if self.state() == ConnectionState::Disconnected {
            self.shared().terminal.get().map(|t| t.reason.clone())
        } else {
            None
        }
    }

    pub fn terminal_error(&self) -> Option<Error> {
        self.shared()
            .terminal
            .get()
            .and_then(|t| t.io_error.clone())
    }
    fn read_error(&self, e: Error) -> Error {
        if e.code() == ErrorCode::Disconnected {
            self.terminal_error().unwrap_or(e)
        } else {
            e
        }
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
        self.shared()
            .hub
            .watch_with_callback(callback)
            .map(|w| self.subscribed(w))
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
        self.shared()
            .hub
            .open_doorbell_watcher(capacity, bell)
            .map(|w| self.subscribed(w))
    }
    pub fn open_state_watcher(&self, capacity: usize, bell: Option<Doorbell>) -> StateWatcher {
        self.shared().hub.open_state_watcher(capacity, bell)
    }
}
