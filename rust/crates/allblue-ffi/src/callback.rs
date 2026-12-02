use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Activity {
    stopped: bool,
    threads: Vec<ThreadId>,
}

/// Each live foreign call has one entry, including calls nested on the same thread.
#[derive(Default)]
pub(crate) struct Callbacks {
    activity: Mutex<Activity>,
    drained: Condvar,
}
impl Callbacks {
    pub(crate) fn enter(&self) -> Option<Invocation<'_>> {
        let mut active = lock(&self.activity);
        if active.stopped {
            return None;
        }
        let id = thread::current().id();
        active.threads.push(id);
        Some(Invocation(self, id))
    }
    pub(crate) fn stop(&self) {
        self.disable();
        if !self.reentrant() {
            self.drain()
        }
    }
    pub(crate) fn disable(&self) {
        lock(&self.activity).stopped = true;
    }
    pub(crate) fn idle(&self) -> bool {
        lock(&self.activity).threads.is_empty()
    }
    pub(crate) fn reentrant(&self) -> bool {
        lock(&self.activity)
            .threads
            .contains(&thread::current().id())
    }
    pub(crate) fn drain(&self) {
        drop(
            self.drained
                .wait_while(lock(&self.activity), |a| !a.threads.is_empty())
                .unwrap_or_else(PoisonError::into_inner),
        );
    }
}
pub(crate) struct Invocation<'a>(&'a Callbacks, ThreadId);
impl Drop for Invocation<'_> {
    fn drop(&mut self) {
        let mut active = lock(&self.0.activity);
        if let Some(index) = active.threads.iter().rposition(|id| *id == self.1) {
            active.threads.swap_remove(index);
        }
        if active.threads.is_empty() {
            self.0.drained.notify_all();
        }
    }
}
