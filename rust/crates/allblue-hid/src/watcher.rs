use crate::report_queue::Queue;
use crate::{ALLBlueHidInfo, HidReport};
use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

/// A bounded arrival queue usable from synchronous and asynchronous consumers.
pub struct HidWatcher<T = HidReport> {
    pub(crate) queue: Arc<Queue<T>>,
    // Discovery owns its OS subscription. Dropping its last owner stops the worker.
    pub(crate) _subscription: Option<Box<dyn Send + Sync>>,
}

pub type HidReportWatcher = HidWatcher<HidReport>;
pub type HidDeviceWatcher = HidWatcher<ALLBlueHidInfo>;

impl<T> Iterator for HidWatcher<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.queue.take(None, |_| Ok(())).ok().map(|(_, item)| item)
    }
}
impl<T> futures_core::Stream for HidWatcher<T> {
    type Item = T;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        self.queue.poll(cx)
    }
}
