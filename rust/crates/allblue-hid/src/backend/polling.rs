use crate::report_queue::{Queue, CAPACITY};
use crate::{ALLBlueHidInfo, HidDeviceWatcher, HidError, HidResult, HidWatcher};
use std::collections::BTreeSet;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct Monitor {
    stop: mpsc::Sender<()>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.thread.take() {
            if worker.thread().id() != thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

pub(crate) fn discover(
    filter: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>,
) -> HidResult<HidDeviceWatcher> {
    let first = super::platform::devices()?;
    let queue = Queue::new(CAPACITY);
    let sink = queue.clone();
    let (stop, cancelled) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("hid-discovery".into())
        .spawn(move || {
            let mut current = first;
            let mut seen = BTreeSet::new();
            loop {
                let mut next = BTreeSet::new();
                for info in current {
                    next.insert(info.id.clone());
                    if !seen.contains(&info.id) && filter.as_ref().is_none_or(|f| f(&info)) {
                        sink.push(info);
                    }
                }
                seen = next;
                if cancelled.recv_timeout(Duration::from_millis(250))
                    != Err(RecvTimeoutError::Timeout)
                {
                    break;
                }
                match super::platform::devices() {
                    Ok(list) => current = list,
                    Err(err) => {
                        sink.close(err);
                        return;
                    }
                }
            }
            sink.close(HidError::disconnected());
        })?;
    Ok(HidWatcher {
        queue,
        _subscription: Some(Box::new(Monitor {
            stop,
            thread: Some(thread),
        })),
    })
}
