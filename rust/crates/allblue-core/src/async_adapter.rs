use crate::{
    Channel, ConnectionState, CustomFlowConfig, Error, ErrorCode, Result, StateWatcher, Watcher,
    WriteMode,
};
use atomic_waker::AtomicWaker;
use std::future::poll_fn;
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::task::Poll;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct ReadWaiters(Mutex<Vec<Arc<AtomicWaker>>>);

impl ReadWaiters {
    fn register(&self, waiter: &Arc<AtomicWaker>) {
        let mut waiters = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !waiters.iter().any(|w| Arc::ptr_eq(w, waiter)) {
            waiters.push(waiter.clone());
        }
    }

    pub(crate) fn wake(&self) {
        let waiters = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        for waiter in waiters {
            waiter.wake();
        }
    }
}

struct ReadWait<'a> {
    readers: &'a ReadWaiters,
    waker: Arc<AtomicWaker>,
    deadline: Option<Instant>,
    timer: Option<mpsc::Sender<()>>,
}

impl ReadWait<'_> {
    fn pending<T>(&mut self) -> Poll<Result<T>> {
        if let Some(deadline) = self.deadline {
            if deadline <= Instant::now() {
                return Poll::Ready(Err(Error::timeout()));
            }
            if self.timer.is_none() {
                // A finite read needs a wake even if no device event arrives.
                // Dropping the sender stops the timer on completion or cancellation.
                let (cancel, rx) = mpsc::channel();
                let wake = self.waker.clone();
                thread::Builder::new()
                    .spawn(move || {
                        if rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                            == Err(mpsc::RecvTimeoutError::Timeout)
                        {
                            wake.wake();
                        }
                    })
                    .map_err(thread_error)?;
                self.timer = Some(cancel);
            }
        }
        Poll::Pending
    }
}

impl Drop for ReadWait<'_> {
    fn drop(&mut self) {
        self.readers
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|w| !Arc::ptr_eq(w, &self.waker));
    }
}

fn thread_error(err: std::io::Error) -> Error {
    Error::new(ErrorCode::Io, err.to_string())
}

// Raw drivers can block in the OS. Run those calls off the executor thread.
// Once submitted a write finishes as one message, even if its future is dropped.
async fn driver_call<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let (tx, rx) = mpsc::channel();
    let waker = Arc::new(AtomicWaker::new());
    let wake = waker.clone();
    thread::Builder::new()
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| Err(Error::new(ErrorCode::Internal, "Driver call panicked")));
            let _ = tx.send(result);
            wake.wake();
        })
        .map_err(thread_error)?;
    poll_fn(|cx| {
        waker.register(cx.waker());
        match rx.try_recv() {
            Ok(result) => Poll::Ready(result),
            Err(mpsc::TryRecvError::Empty) => Poll::Pending,
            Err(mpsc::TryRecvError::Disconnected) => Poll::Ready(Err(Error::disconnected())),
        }
    })
    .await
}

/// Runtime-independent view of the same ring and watcher hub. Reads register
/// a waker and timed waits use a cancellable timer thread. Potentially blocking
/// driver writes and closes execute on a worker thread per submitted call.
#[derive(Clone)]
pub struct AsyncChannel(Channel);

impl AsyncChannel {
    pub fn from_channel(channel: Channel) -> Self {
        Self(channel)
    }
    pub fn into_inner(self) -> Channel {
        self.0
    }

    pub fn state(&self) -> ConnectionState {
        self.0.state()
    }
    pub fn disconnect_reason(&self) -> Option<crate::DisconnectReason> {
        self.0.disconnect_reason()
    }
    pub fn max_packet_size(&self) -> usize {
        self.0.max_packet_size()
    }
    pub fn driver_as<T: 'static>(&self) -> Option<&T> {
        self.0.driver_as()
    }

    /// After submission the whole message remains scheduled if the future is dropped.
    pub async fn write(&self, data: &[u8], mode: WriteMode) -> Result<()> {
        let shared = self.0.shared().clone();
        let data = data.to_owned();
        let ticket = shared.write_ticket();
        driver_call(move || {
            shared
                .tracked_write(&data, mode, ticket, None)
                .error
                .map_or(Ok(()), Err)
        })
        .await
    }

    pub async fn write_report(
        &self,
        data: &[u8],
        mode: WriteMode,
        on_submitted: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<crate::WriteReport> {
        let shared = self.0.shared().clone();
        let ticket = shared.write_ticket();
        let data = data.to_owned();
        driver_call(move || {
            let callback = on_submitted.as_deref().map(|f| f as &(dyn Fn() + Sync));
            Ok(shared.tracked_write(&data, mode, ticket, callback))
        })
        .await
    }

    pub fn cancel_writes(&self) {
        self.0.cancel_writes();
    }

    async fn read_buffer(
        &self,
        buf: &mut [u8],
        timeout: Option<Duration>,
        exact: bool,
    ) -> Result<usize> {
        let size = buf.len();
        if size == 0 {
            return Ok(0);
        }
        let mut wait = ReadWait {
            readers: &self.0.shared().readers,
            deadline: timeout.and_then(|t| Instant::now().checked_add(t)),
            waker: Arc::new(AtomicWaker::new()),
            timer: None,
        };
        let mut offset = 0;
        poll_fn(|cx| {
            wait.waker.register(cx.waker());
            wait.readers.register(&wait.waker);
            if exact && self.state() == ConnectionState::Disconnected {
                self.0.read_exact(&mut buf[offset..], Duration::ZERO)?;
                return Poll::Ready(Ok(size));
            }
            let n = self.try_read(&mut buf[offset..])?;
            offset += n;
            if offset == size || (n > 0 && !exact) {
                Poll::Ready(Ok(offset))
            } else {
                wait.pending()
            }
        })
        .await
    }

    pub async fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> Result<usize> {
        self.read_buffer(buf, timeout, false).await
    }
    pub async fn read_exact(&self, buf: &mut [u8], timeout: Duration) -> Result<()> {
        self.read_buffer(buf, Some(timeout), true).await.map(|_| ())
    }
    pub fn try_read(&self, buf: &mut [u8]) -> Result<usize> {
        self.0.try_read(buf)
    }
    pub fn clear_read_buffer(&self) {
        self.0.clear_read_buffer();
    }
    pub fn watch_bytes(&self) -> crate::Watcher {
        self.watch()
    }
    pub fn watch_bytes_with_options(&self, options: crate::WatcherOptions) -> crate::Watcher {
        self.0.watch_bytes_with_options(options)
    }
    pub fn watch_packets_with_options(
        &self,
        options: crate::WatcherOptions,
    ) -> crate::PacketWatcher {
        self.0.watch_packets_with_options(options)
    }
    pub fn watch_packets(&self) -> crate::PacketWatcher {
        self.0.watch_packets()
    }
    pub fn watch(&self) -> Watcher {
        self.0.watch()
    }
    pub fn watch_state(&self) -> StateWatcher {
        self.0.watch_state()
    }
    pub fn set_custom_flow(&self, config: Option<CustomFlowConfig>) -> Result<()> {
        self.0.set_custom_flow(config)
    }
    pub async fn close(&self) -> Result<()> {
        let shared = self.0.shared().clone();
        driver_call(move || shared.close()).await
    }
}
