use super::{lock, Arc, Condvar, Mutex, PoisonError, RefCell, CURRENT_HUBS};
use std::marker::PhantomData;
use std::rc::Rc;

struct Done {
    delivered: Mutex<bool>,
    changed: Condvar,
}

pub(super) struct Ticket(Arc<Done>);
impl Drop for Ticket {
    fn drop(&mut self) {
        *lock(&self.0.delivered) = true;
        self.0.changed.notify_one();
    }
}

thread_local! {
    // None outside an injection. Allocate the completion signal only when a
    // custom driver actually publishes a callback during the scope.
    static BATCH: RefCell<Option<Option<Arc<Ticket>>>> = const { RefCell::new(None) };
}

/// Complete callbacks from a synchronous custom-driver injection on this
/// thread. Nested writes share the outer batch. A callback never waits on itself.
#[doc(hidden)]
pub struct CallbackBatch {
    outer: bool,
    _thread: PhantomData<Rc<()>>,
}

impl CallbackBatch {
    pub fn begin() -> Self {
        let outer = CURRENT_HUBS.with_borrow(|h| h.is_empty())
            && BATCH.with_borrow_mut(|batch| {
                if batch.is_some() {
                    false
                } else {
                    *batch = Some(None);
                    true
                }
            });
        Self {
            outer,
            _thread: PhantomData,
        }
    }
}

pub(super) fn ticket() -> Option<Arc<Ticket>> {
    BATCH.with_borrow_mut(|slot| {
        let batch = slot.as_mut()?;
        Some(
            batch
                .get_or_insert_with(|| {
                    Arc::new(Ticket(Arc::new(Done {
                        delivered: Mutex::new(false),
                        changed: Condvar::new(),
                    })))
                })
                .clone(),
        )
    })
}

impl Drop for CallbackBatch {
    fn drop(&mut self) {
        if self.outer {
            if let Some(ticket) = BATCH.with_borrow_mut(Option::take).flatten() {
                let signal = ticket.0.clone();
                drop(ticket);
                drop(
                    signal
                        .changed
                        .wait_while(lock(&signal.delivered), |done| !*done)
                        .unwrap_or_else(PoisonError::into_inner),
                );
            }
        }
    }
}
