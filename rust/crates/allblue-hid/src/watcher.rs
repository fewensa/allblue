use crate::report_queue::Queue;
use crate::{ALLBlueHidInfo, HidReport, HidResult};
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

/// Yield queued items before delivering the terminal provider error once.
pub struct HidResultStream<T> {
    watcher: HidWatcher<T>,
    ended: bool,
}
impl<T> HidWatcher<T> {
    pub fn into_results(self) -> HidResultStream<T> {
        HidResultStream {
            watcher: self,
            ended: false,
        }
    }
}
impl<T> futures_core::Stream for HidResultStream<T> {
    type Item = HidResult<T>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.ended {
            return Poll::Ready(None);
        }
        match self.watcher.queue.poll(cx) {
            Poll::Ready(None) => {
                self.ended = true;
                Poll::Ready(self.watcher.queue.terminal_error().map(Err))
            }
            other => other.map(|next| next.map(Ok)),
        }
    }
}
