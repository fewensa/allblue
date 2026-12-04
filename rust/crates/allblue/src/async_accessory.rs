use crate::{
    classic::{
        show_accessory_picker_with_timeout, watch_accessories, AccessoryEvent, AccessoryWatcher,
    },
    Error, ErrorCode, Result,
};
use futures_channel::mpsc::{self, UnboundedReceiver};
use futures_core::Stream;
use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

pub async fn show_accessory_picker_async() -> Result<()> {
    show_accessory_picker_with_timeout_async(Duration::from_secs(60)).await
}

pub async fn show_accessory_picker_with_timeout_async(timeout: Duration) -> Result<()> {
    crate::async_channel::submit(move || show_accessory_picker_with_timeout(timeout))?.await
}

/// Dropping the stream unregisters the observer and wakes its reader.
pub struct AsyncAccessoryWatcher {
    watch: Arc<AccessoryWatcher>,
    events: UnboundedReceiver<AccessoryEvent>,
}

pub async fn watch_accessories_async() -> Result<AsyncAccessoryWatcher> {
    crate::async_channel::submit(|| {
        let watch = Arc::new(watch_accessories()?);
        let reader = watch.clone();
        let (send, events) = mpsc::unbounded();
        std::thread::Builder::new()
            .name("classic-accessories".into())
            .spawn(move || {
                while let Some(event) = reader.next(true) {
                    if send.unbounded_send(event).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
        Ok(AsyncAccessoryWatcher { watch, events })
    })?
    .await
}

impl Stream for AsyncAccessoryWatcher {
    type Item = AccessoryEvent;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.events).poll_next(cx)
    }
}

impl Drop for AsyncAccessoryWatcher {
    fn drop(&mut self) {
        self.watch.stop();
    }
}

#[cfg(all(test, not(target_vendor = "apple")))]
#[test]
fn async_caller_receives_host_limit() {
    let pick = futures_lite::future::block_on(show_accessory_picker_async());
    assert!(matches!(pick,Err(e) if e.code() == ErrorCode::Unsupported));
    let watch = futures_lite::future::block_on(watch_accessories_async());
    assert!(matches!(watch,Err(e) if e.code() == ErrorCode::Unsupported));
}
