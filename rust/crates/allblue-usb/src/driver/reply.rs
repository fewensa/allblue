use std::mem;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android"
))]
use std::sync::mpsc::RecvError;
use std::sync::{mpsc::RecvTimeoutError, Arc, Condvar, Mutex, MutexGuard};
#[cfg(any(
    test,
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos",
    windows
))]
use std::time::Duration;
use std::time::Instant;

enum Slot<T> {
    Waiting,
    Ready(T),
    Closed,
}

struct Reply<T> {
    slot: Mutex<Slot<T>>,
    changed: Condvar,
}

impl<T> Reply<T> {
    fn lock(&self) -> MutexGuard<'_, Slot<T>> {
        self.slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn finish(&self, terminal: Slot<T>) {
        let mut slot = self.lock();
        if matches!(*slot, Slot::Waiting) {
            *slot = terminal;
            self.changed.notify_one();
        }
    }
}

pub(crate) struct Sender<T>(Option<Arc<Reply<T>>>);
pub(crate) struct Receiver<T>(Arc<Reply<T>>);

pub(crate) fn channel<T>() -> (Sender<T>, Receiver<T>) {
    let reply = Arc::new(Reply {
        slot: Mutex::new(Slot::Waiting),
        changed: Condvar::new(),
    });
    (Sender(Some(reply.clone())), Receiver(reply))
}

impl<T> Sender<T> {
    pub(crate) fn send(mut self, value: T) {
        if let Some(reply) = self.0.take() {
            reply.finish(Slot::Ready(value));
        }
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        if let Some(reply) = &self.0 {
            reply.finish(Slot::Closed);
        }
    }
}

impl<T> Receiver<T> {
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "android"
    ))]
    pub(crate) fn recv(self) -> Result<T, RecvError> {
        self.wait(None).map_err(|_| RecvError)
    }

    #[cfg(any(
        test,
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "macos",
        windows
    ))]
    pub(crate) fn recv_timeout(self, timeout: Duration) -> Result<T, RecvTimeoutError> {
        self.wait(Instant::now().checked_add(timeout))
    }

    fn wait(self, deadline: Option<Instant>) -> Result<T, RecvTimeoutError> {
        let mut slot = self.0.lock();
        loop {
            match mem::replace(&mut *slot, Slot::Closed) {
                Slot::Ready(value) => return Ok(value),
                Slot::Closed => return Err(RecvTimeoutError::Disconnected),
                Slot::Waiting => {}
            }
            *slot = Slot::Waiting;
            slot = match deadline {
                Some(deadline) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        *slot = Slot::Closed;
                        return Err(RecvTimeoutError::Timeout);
                    }
                    self.0
                        .changed
                        .wait_timeout(slot, remaining)
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .0
                }
                None => self
                    .0
                    .changed
                    .wait(slot)
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            };
        }
    }
}

impl<T> Drop for Receiver<T> {
    fn drop(&mut self) {
        let previous = mem::replace(&mut *self.0.lock(), Slot::Closed);
        drop(previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_value_wins_over_immediate_timeout() {
        let (send, receive) = channel();
        send.send(42);
        assert_eq!(receive.recv_timeout(Duration::ZERO), Ok(42));
    }

    #[test]
    fn dropped_sender_wins_over_immediate_timeout() {
        let (send, receive) = channel::<()>();
        drop(send);
        assert_eq!(
            receive.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Disconnected)
        );
    }
}
