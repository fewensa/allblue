use crate::{Error, ErrorCode, Result};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

/// An initial snapshot followed by changes sampled from the same observation source.
pub struct BleObserver<T> {
    worker: Option<std::thread::JoinHandle<()>>,
    stop: Arc<(Mutex<bool>, Condvar)>,
    interrupt: mpsc::Sender<Result<T>>,
    values: Mutex<mpsc::Receiver<Result<T>>>,
}
impl<T: Send + Clone + PartialEq + 'static> BleObserver<T> {
    pub fn new(
        interval: Duration,
        sample: impl Fn() -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let mut last = sample()?;
        let (send, receive) = mpsc::channel();
        let _ = send.send(Ok(last.clone()));
        let interrupt = send.clone();
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let wake = stop.clone();
        let worker = crate::spawn_worker(
            Some("ble-observer"),
            Box::new(move || loop {
                let lock = wake.0.lock().unwrap_or_else(|e| e.into_inner());
                let (stopped, _) = wake
                    .1
                    .wait_timeout_while(lock, interval, |s| !*s)
                    .unwrap_or_else(|e| e.into_inner());
                if *stopped {
                    return;
                }
                drop(stopped);
                match sample() {
                    Ok(value) if value != last => {
                        last = value.clone();
                        if send.send(Ok(value)).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        let _ = send.send(Err(error));
                        return;
                    }
                }
            }),
        )
        .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(Self {
            worker: Some(worker),
            stop,
            interrupt,
            values: Mutex::new(receive),
        })
    }

    pub fn next(&self, timeout: Duration) -> Result<T> {
        let cancelled = || *self.stop.0.lock().unwrap_or_else(|e| e.into_inner());
        if cancelled() {
            return Err(Error::cancelled("BLE observation cancelled"));
        }
        let value = self
            .values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recv_timeout(timeout);
        if cancelled() {
            return Err(Error::cancelled("BLE observation cancelled"));
        }
        value.map_err(|e| match e {
            mpsc::RecvTimeoutError::Disconnected => Error::disconnected(),
            mpsc::RecvTimeoutError::Timeout => Error::timeout(),
        })?
    }
}
impl<T> BleObserver<T> {
    pub fn cancel(&self) {
        let mut stopped = self.stop.0.lock().unwrap_or_else(|e| e.into_inner());
        if *stopped {
            return;
        }
        *stopped = true;
        let _ = self
            .interrupt
            .send(Err(Error::cancelled("BLE observation cancelled")));
        self.stop.1.notify_all();
    }
}
impl<T> Drop for BleObserver<T> {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            if worker.thread().id() != std::thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}
