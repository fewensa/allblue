use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Activity {
    stopped: bool,
    threads: HashMap<ThreadId, usize>,
}

/// Count nested foreign calls per thread so cancellation can safely re-enter.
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
        *active.threads.entry(id).or_default() += 1;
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
            .contains_key(&thread::current().id())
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
        if let Some(depth) = active.threads.get_mut(&self.1) {
            *depth -= 1;
            if *depth == 0 {
                active.threads.remove(&self.1);
            }
        }
        if active.threads.is_empty() {
            self.0.drained.notify_all();
        }
    }
}
