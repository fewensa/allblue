//! Apple Classic transport and ownership of its native run loops.
use allblue_core::{Error, ErrorCode};
pub(crate) fn missing(message: &str) -> Error {
    Error::new(ErrorCode::NotFound, message)
}

#[path = "apple_protocol.rs"]
mod protocol;
pub(crate) use protocol::{select_protocol, validate as validate_protocol};

#[cfg(target_vendor = "apple")]
pub use platform::AppleClassic;
#[cfg(target_os = "macos")]
pub(crate) use platform::{snapshot, Control, Events, Notifications, Service};
#[cfg(target_vendor = "apple")]
mod platform {
    use super::{missing, select_protocol};
    use crate::{
        discovery::ScanSink, ClassicBackend, ClassicConnection, ClassicDetail, ClassicDevice,
        ClassicEndpoint,
    };
    use allblue_core::{
        Channel, ConnectionState, DiscoveryBackend, Error, ErrorCode, InboundSink, RawDriver,
        Result, Transport,
    };
    use allblue_pal::objc_ext::RetainedObjcPtr as Retained;
    use core_foundation::{base::TCFType, runloop::*};
    use objc2::{
        define_class, msg_send, rc::autoreleasepool, runtime::ProtocolObject, AnyThread,
        DefinedClass,
    };
    use objc2_external_accessory::*;
    use objc2_foundation::*;
    use std::{
        any::Any,
        ptr::{self, NonNull},
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc, Arc, Mutex,
        },
        thread,
        time::{Duration, Instant},
    };

    pub(crate) struct Control {
        stopped: AtomicBool,
        run_loop: CFRunLoop,
        source: CFRunLoopSource,
    }
    // SAFETY: the source has no context data and Core Foundation permits signalling it across threads.
    unsafe impl Send for Control {}
    // SAFETY: cross-thread callers only signal the retained source or wake and stop the retained loop.
    unsafe impl Sync for Control {}
    impl Control {
        fn install() -> Result<Self> {
            extern "C" fn wake(_: *const std::ffi::c_void) {}
            let mut context = CFRunLoopSourceContext {
                version: 0,
                info: ptr::null_mut(),
                retain: None,
                release: None,
                copyDescription: None,
                equal: None,
                hash: None,
                schedule: None,
                cancel: None,
                perform: wake,
            };
            // SAFETY: version zero copies this initialized context and the callback has static lifetime.
            let raw = unsafe { CFRunLoopSourceCreate(ptr::null(), 0, &mut context) };
            let raw = NonNull::new(raw)
                .ok_or_else(|| Error::new(ErrorCode::Io, "Missing run-loop source"))?;
            // SAFETY: the create function returned a non-null owned source.
            let source = unsafe { CFRunLoopSource::wrap_under_create_rule(raw.as_ptr()) };
            let rl = CFRunLoop::get_current();
            rl.add_source(&source, mode());
            Ok(Self {
                run_loop: rl,
                source,
                stopped: false.into(),
            })
        }
        pub(crate) fn wake(&self) {
            // SAFETY: the run loop and its source stay retained through both calls.
            unsafe {
                CFRunLoopSourceSignal(self.source.as_concrete_TypeRef());
                CFRunLoopWakeUp(self.run_loop.as_concrete_TypeRef());
            }
        }
    }
    impl Drop for Control {
        fn drop(&mut self) {
            self.run_loop.remove_source(&self.source, mode());
        }
    }
    fn mode() -> CFRunLoopMode {
        // SAFETY: this immutable framework constant lives for the process lifetime.
        unsafe { kCFRunLoopDefaultMode }
    }

    impl Control {
        pub(crate) fn is_stopped(&self) -> bool {
            self.stopped.load(Ordering::Acquire)
        }
        pub(crate) fn stop(&self) {
            self.stopped.store(true, Ordering::Release);
            self.run_loop.stop();
            self.wake();
        }
        pub(crate) fn wait(&self, deadline: Option<Instant>) -> Result<()> {
            if self.is_stopped() {
                return Err(Error::disconnected());
            }
            let duration = deadline.map_or(Duration::from_secs(86400), |d| {
                d.saturating_duration_since(Instant::now())
            });
            if duration.is_zero() {
                return Err(Error::timeout());
            }
            autoreleasepool(|_| CFRunLoop::run_in_mode(mode(), duration, true));
            Ok(())
        }
    }

    pub(crate) trait Service {
        fn writable(&self) -> bool {
            false
        }
        fn write(&self, _: &mut [u8]) -> Result<usize> {
            Err(Error::disconnected())
        }
        fn mtu(&self) -> usize {
            4096
        }
    }
    type Request = (Vec<u8>, mpsc::Sender<Result<usize>>);
    struct Worker {
        control: Arc<Control>,
        tx: mpsc::Sender<Request>,
        thread: Mutex<Option<thread::JoinHandle<()>>>,
        mtu: usize,
    }
    impl Worker {
        fn start(
            deadline: Instant,
            setup: impl FnOnce(Arc<Control>) -> Result<Box<dyn Service>> + Send + 'static,
        ) -> Result<Self> {
            let (ready, opened) = mpsc::channel();
            let (tx, rx) = mpsc::channel::<Request>();
            let thread = thread::Builder::new()
                .name("classic-apple".into())
                .spawn(move || {
                    let init = autoreleasepool(|_| {
                        let owner = Arc::new(Control::install()?);
                        let service = setup(owner.clone())?;
                        Ok((owner, service))
                    });
                    let (owner, service) = match init {
                        Ok(pair) => pair,
                        Err(e) => {
                            let _ = ready.send(Err(e));
                            return;
                        }
                    };
                    let mut pending = None;
                    if ready.send(Ok((owner.clone(), service.mtu()))).is_ok() {
                        while !owner.is_stopped() {
                            if let Some((mut bytes, reply)) =
                                pending.take().or_else(|| rx.try_recv().ok())
                            {
                                if service.writable() {
                                    let result = autoreleasepool(|_| service.write(&mut bytes));
                                    let _ = reply.send(result);
                                    continue;
                                }
                                pending = Some((bytes, reply));
                            }
                            let _ = owner.wait(None);
                        }
                    }
                    autoreleasepool(|_| drop(service));
                })
                .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
            let (control, mtu) = opened
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|e| match e {
                    mpsc::RecvTimeoutError::Disconnected => Error::disconnected(),
                    _ => Error::timeout(),
                })??;
            Ok(Self {
                control,
                tx,
                thread: Mutex::new(Some(thread)),
                mtu,
            })
        }
        fn send(&self, bytes: &[u8]) -> Result<usize> {
            if self.control.run_loop == CFRunLoop::get_current() {
                return Err(Error::new(ErrorCode::Busy, "Reentrant stream write"));
            }
            let (reply, result) = mpsc::channel();
            let n = bytes.len().min(self.mtu);
            self.tx
                .send((bytes[..n].to_vec(), reply))
                .map_err(|_| Error::disconnected())?;
            self.control.wake();
            result.recv().map_err(|_| Error::disconnected())?
        }
    }
    impl DiscoveryBackend for Worker {
        fn stop(&self) {
            self.control.stop();
            let handle = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(h) = handle.filter(|h| h.thread().id() != thread::current().id()) {
                let _ = h.join();
            }
        }
    }
    impl Drop for Worker {
        fn drop(&mut self) {
            self.stop();
        }
    }

    pub(crate) struct Events {
        sink: Arc<dyn InboundSink>,
        ready: AtomicBool,
    }
    impl Events {
        pub(crate) fn data(&self, bytes: &[u8]) {
            self.sink.push_data(bytes);
        }
        pub(crate) fn writable(&self, ready: bool) {
            self.ready.store(ready, Ordering::Release);
            if ready {
                self.sink.notify_write_ready();
            }
        }
        pub(crate) fn end(&self) {
            self.sink
                .notify_state_changed(ConnectionState::Disconnected);
        }
    }
    struct Connection {
        worker: Worker,
        events: Arc<Events>,
    }
    struct StreamAdapter(Channel);
    impl ClassicConnection for StreamAdapter {
        fn read(&self, buf: &mut [u8]) -> Result<usize> {
            self.0.read(buf, None)
        }
        fn write(&self, bytes: &[u8]) -> Result<usize> {
            self.0.write(bytes, allblue_core::WriteMode::Chunked)?;
            Ok(bytes.len())
        }
        fn close(&self) -> Result<()> {
            self.0.close()
        }
    }
    impl RawDriver for Connection {
        fn transport(&self) -> Option<Transport> {
            Some(Transport::Classic)
        }
        fn max_packet_size(&self) -> usize {
            self.worker.mtu
        }
        fn is_write_ready(&self) -> bool {
            self.events.ready.load(Ordering::Acquire)
        }
        fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
            self.worker.send(bytes)
        }
        fn close(&self) -> Result<()> {
            self.worker.stop();
            Ok(())
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    #[derive(Default)]
    pub struct AppleClassic;
    impl AppleClassic {
        /// Open with direct native data, disconnect, and write-ready callbacks.
        pub fn open(&self, mut endpoint: ClassicEndpoint) -> Result<Channel> {
            if endpoint.channel.overflow_policy == allblue_core::OverflowPolicy::TransportDefault {
                endpoint.channel.overflow_policy = allblue_core::OverflowPolicy::Block;
            }
            if endpoint.device_id.is_empty() || endpoint.connect_timeout.is_zero() {
                return Err(Error::new(ErrorCode::InvalidArg, "Invalid ID or timeout"));
            }
            if endpoint.direct_channel()?.is_some() && !cfg!(target_os = "macos") {
                return Err(Error::new(
                    ErrorCode::Unsupported,
                    "ExternalAccessory sessions select an MFi protocol",
                ));
            }
            let deadline = endpoint.deadline()?;
            Channel::open_stream_with(endpoint.channel.clone(), |sink| {
                let ready = AtomicBool::new(false);
                let events = Arc::new(Events { sink, ready });
                let handler = events.clone();
                let worker = Worker::start(deadline, move |control| {
                    #[cfg(target_os = "macos")]
                    if native::uses_rfcomm(true, endpoint.mfi_protocol.as_deref()) {
                        return native::rfcomm(&endpoint, deadline, control, handler);
                    }
                    session(&endpoint, deadline, control, handler)
                })?;
                Ok(Box::new(Connection { worker, events }))
            })
        }
    }
    impl ClassicBackend for AppleClassic {
        fn devices(&self) -> Result<Vec<ClassicDevice>> {
            Ok(autoreleasepool(|_| native::snapshot()))
        }
        fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
            let deadline = Instant::now() + Duration::from_secs(10);
            Ok(Box::new(Worker::start(deadline, move |ctl| {
                native::scan(sink, ctl)
            })?))
        }
        fn connect(&self, endpoint: &ClassicEndpoint) -> Result<Arc<dyn ClassicConnection>> {
            let mut endpoint = endpoint.clone();
            endpoint.channel.overflow_policy = allblue_core::OverflowPolicy::Block;
            Ok(Arc::new(StreamAdapter(self.open(endpoint)?)))
        }
    }
    #[cfg(not(target_os = "macos"))]
    use self as native;
    #[cfg(target_os = "macos")]
    use crate::backend::macos_iobt as native;

    pub(crate) fn snapshot() -> Vec<ClassicDevice> {
        accessories().iter().map(|a| accessory(&a)).collect()
    }
    #[cfg(not(target_os = "macos"))]
    fn scan(sink: Arc<dyn ScanSink>, _: Arc<Control>) -> Result<Box<dyn Service>> {
        Ok(Box::new(Notifications::scan(sink)))
    }
    impl Service for Notifications {}
    fn accessories() -> Retained<NSArray<EAAccessory>> {
        // SAFETY: the manager returns a retained snapshot with EAAccessory elements.
        unsafe { EAAccessoryManager::sharedAccessoryManager().connectedAccessories() }
    }
    fn accessory(a: &EAAccessory) -> ClassicDevice {
        // SAFETY: all getters borrow a live accessory and return owned Foundation values.
        unsafe {
            ClassicDevice {
                id: a.connectionID().to_string(),
                name: Some(a.name().to_string()),
                detail: ClassicDetail {
                    class_of_device: None,
                    paired: true,
                    rssi: None,
                    spp_uuids: vec![],
                    mfi_protocols: a
                        .protocolStrings()
                        .iter()
                        .map(|s| s.to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                },
            }
        }
    }

    enum Observe {
        Scan(Arc<dyn ScanSink>),
        Session(usize, Arc<Control>),
    }
    define_class!(
        // SAFETY: NSObject has no subclassing requirements and the ivars are initialized before use.
        #[unsafe(super(NSObject))]
        #[name = "ALLBlueAccessoryObserver"]
        #[ivars = Observe]
        struct Observer;
        impl Observer {
            #[unsafe(method(accessoryChanged:))]
            fn changed(&self, note: &NSNotification) {
                // SAFETY: the key is the framework constant for an EAAccessory notification payload.
                let key = unsafe { EAAccessoryKey };
                let Some(obj) = note.userInfo().and_then(|info| info.objectForKey(key)) else {
                    return;
                };
                let Some(a) = obj.downcast_ref::<EAAccessory>() else {
                    return;
                };
                match self.ivars() {
                    Observe::Scan(sink) => {
                        // A scan reports available devices. Disconnects have no removal event in ScanSink.
                        // SAFETY: the notification name is an immutable framework constant.
                        if *note.name() == *unsafe { EAAccessoryDidConnectNotification } {
                            sink.found(accessory(a));
                        }
                    }
                    Observe::Session(id, control) => {
                        // SAFETY: a is the live accessory carried by this disconnect notification.
                        if unsafe { a.connectionID() } == *id {
                            control.stop();
                        }
                    }
                }
            }
        }
    );
    static REGISTRATIONS: Mutex<usize> = Mutex::new(0);
    pub(crate) struct Notifications(Retained<Observer>);
    impl Notifications {
        pub(crate) fn scan(sink: Arc<dyn ScanSink>) -> Self {
            Self::new(Observe::Scan(sink))
        }
        fn new(observe: Observe) -> Self {
            let scan = matches!(observe, Observe::Scan(_));
            let obj = Observer::alloc().set_ivars(observe);
            // SAFETY: init completes the allocated observer; its selector accepts one notification.
            unsafe {
                let obj: Retained<Observer> = msg_send![super(obj), init];
                let center = NSNotificationCenter::defaultCenter();
                let selector = objc2::sel!(accessoryChanged:);
                let register = |name| {
                    center.addObserver_selector_name_object(&obj, selector, Some(name), None)
                };
                if scan {
                    register(EAAccessoryDidConnectNotification);
                }
                register(EAAccessoryDidDisconnectNotification);
                let mut count = REGISTRATIONS.lock().unwrap_or_else(|e| e.into_inner());
                if *count == 0 {
                    EAAccessoryManager::sharedAccessoryManager().registerForLocalNotifications();
                }
                *count += 1;
                Self(obj)
            }
        }
    }
    impl Drop for Notifications {
        fn drop(&mut self) {
            // SAFETY: remove the same live observer from the same center before releasing it.
            unsafe {
                NSNotificationCenter::defaultCenter().removeObserver(&self.0);
                let mut count = REGISTRATIONS.lock().unwrap_or_else(|e| e.into_inner());
                *count -= 1;
                if *count == 0 {
                    EAAccessoryManager::sharedAccessoryManager().unregisterForLocalNotifications();
                }
            }
        }
    }

    struct StreamState {
        events: Arc<Events>,
        control: Arc<Control>,
    }
    define_class!(
        // SAFETY: NSObject has no subclassing requirements; streams deliver events on their owner loop.
        #[unsafe(super(NSObject))]
        #[name = "ALLBlueClassicStreamDelegate"]
        #[ivars=StreamState]
        struct StreamDelegate;
        // SAFETY: the superclass provides NSObjectProtocol.
        unsafe impl NSObjectProtocol for StreamDelegate {}
        // SAFETY: the callback matches NSStreamDelegate and borrows streams only during delivery.
        unsafe impl NSStreamDelegate for StreamDelegate {
            #[unsafe(method(stream:handleEvent:))]
            fn stream_handle_event(&self, stream: &NSStream, event: NSStreamEvent) {
                let state = self.ivars();
                match event {
                    NSStreamEvent::HasSpaceAvailable => state.events.writable(true),
                    NSStreamEvent::HasBytesAvailable => {
                        if let Some(input) = stream.downcast_ref::<NSInputStream>() {
                            let mut buf = [0; 4096];
                            // SAFETY: read receives a writable buffer of exactly the supplied size.
                            let n = unsafe {
                                input.read_maxLength(NonNull::from(&mut buf[0]), buf.len())
                            };
                            if n > 0 {
                                state.events.data(&buf[..n as usize]);
                            } else {
                                state.control.stop();
                            }
                        }
                    }
                    NSStreamEvent::EndEncountered | NSStreamEvent::ErrorOccurred => {
                        state.control.stop()
                    }
                    _ => {}
                }
            }
        }
    );
    struct Streams {
        input: Retained<NSInputStream>,
        output: Retained<NSOutputStream>,
        delegate: Retained<StreamDelegate>,
        _session: Retained<EASession>,
        _notifications: Notifications,
    }
    impl Service for Streams {
        fn writable(&self) -> bool {
            self.output.hasSpaceAvailable()
        }
        fn write(&self, buf: &mut [u8]) -> Result<usize> {
            let Some(first) = buf.first_mut() else {
                return Ok(0);
            };
            // SAFETY: the output stream runs on this thread and borrows the slice only for this call.
            let n = unsafe { self.output.write_maxLength(NonNull::from(first), buf.len()) };
            self.delegate.ivars().events.writable(self.writable());
            if n > 0 {
                Ok(n as usize)
            } else {
                self.delegate.ivars().control.stop();
                Err(Error::disconnected())
            }
        }
    }
    impl Drop for Streams {
        fn drop(&mut self) {
            // SAFETY: the streams were scheduled on this loop; the delegate remains alive during teardown.
            unsafe {
                for stream in [&*self.input as &NSStream, &*self.output] {
                    stream.setDelegate(None);
                    stream.close();
                    stream.removeFromRunLoop_forMode(
                        &NSRunLoop::currentRunLoop(),
                        NSDefaultRunLoopMode,
                    );
                }
            }
            self.delegate.ivars().events.end();
        }
    }
    pub(crate) fn session(
        ep: &ClassicEndpoint,
        deadline: Instant,
        control: Arc<Control>,
        events: Arc<Events>,
    ) -> Result<Box<dyn Service>> {
        let declared = super::protocol::declared();
        super::validate_protocol(ep.mfi_protocol.as_deref(), &declared)?;
        let a = accessories()
            .iter()
            .find(|a| {
                // SAFETY: these getters borrow a live accessory from the retained snapshot.
                unsafe {
                    ep.device_id == a.connectionID().to_string()
                        || ep.device_id == a.serialNumber().to_string()
                }
            })
            .ok_or_else(|| missing("No connected accessory with the requested ID"))?;
        let protocols = accessory(&a).detail.mfi_protocols;
        let protocol = select_protocol(ep.mfi_protocol.as_deref(), &protocols, &declared)?;
        // SAFETY: the selected protocol belongs to this accessory. The session, streams and delegate
        // are retained together and are opened, used and unscheduled exclusively on this run loop.
        unsafe {
            let notifications =
                Notifications::new(Observe::Session(a.connectionID(), control.clone()));
            let protocol = NSString::from_str(protocol);
            let session =
                EASession::initWithAccessory_forProtocol(EASession::alloc(), &a, &protocol)
                    .ok_or_else(|| missing("Could not open accessory protocol session"))?;
            let input = session.inputStream().ok_or_else(Error::disconnected)?;
            let output = session.outputStream().ok_or_else(Error::disconnected)?;
            let obj = StreamDelegate::alloc().set_ivars(StreamState {
                control: control.clone(),
                events,
            });
            let delegate: Retained<StreamDelegate> = msg_send![super(obj), init];
            let streams = Streams {
                input,
                output,
                delegate,
                _session: session,
                _notifications: notifications,
            };
            for s in [&*streams.input as &NSStream, &*streams.output] {
                s.setDelegate(Some(ProtocolObject::from_ref(&*streams.delegate)));
                s.scheduleInRunLoop_forMode(&NSRunLoop::currentRunLoop(), NSDefaultRunLoopMode);
                s.open();
            }
            for stream in [&*streams.input as &NSStream, &*streams.output] {
                while stream.streamStatus() == NSStreamStatus::Opening {
                    control.wait(Some(deadline))?;
                }
                if stream.streamStatus() != NSStreamStatus::Open {
                    return Err(Error::disconnected());
                }
            }
            streams.delegate.ivars().events.writable(streams.writable());
            Ok(Box::new(streams))
        }
    }
}
