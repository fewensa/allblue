use crate::{
    io_adapter::{io_error, read_result},
    ALLBlue, Channel, CustomFlowConfig, Endpoint, Error, ErrorCode, Result, StdIoBuilder,
    StdIoChannel, WriteMode,
};
use futures_channel::oneshot;
use futures_io::{AsyncRead, AsyncWrite};
use std::{
    future::Future,
    io,
    pin::Pin,
    task::{ready, Context, Poll},
};

type Task<T> = Pin<Box<dyn Future<Output = Result<T>> + Send + Sync>>;
pub type OpenFuture = Pin<Box<dyn Future<Output = Result<AsyncChannel>> + Send>>;

fn submit<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<Task<T>> {
    let (send, receive) = oneshot::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let _ = send.send(work());
        })
        .map_err(|e| Error::new(ErrorCode::Io, e.to_string()))?;
    Ok(Box::pin(async move {
        receive
            .await
            .map_err(|_| Error::new(ErrorCode::Internal, "Driver worker stopped"))?
    }))
}

pub(crate) fn open(endpoint: Endpoint) -> OpenFuture {
    open_task(move || ALLBlue::open(endpoint))
}

pub(crate) fn open_task(work: impl FnOnce() -> Result<Channel> + Send + 'static) -> OpenFuture {
    Box::pin(async move { submit(work)?.await.map(Channel::into_async) })
}

/// Runtime-independent channel with a one-write buffer for the async I/O traits.
/// Flush that buffer before mixing trait writes with message-oriented operations.
pub struct AsyncChannel {
    core: allblue_core::AsyncChannel,
    first_byte: Option<Task<u8>>,
    flush: Option<Task<()>>,
    closing: Option<Task<()>>,
}

impl From<Channel> for AsyncChannel {
    fn from(ch: Channel) -> Self {
        Self {
            core: allblue_core::AsyncChannel::from_channel(ch.0),
            first_byte: None,
            flush: None,
            closing: None,
        }
    }
}

impl AsyncChannel {
    #[cfg(feature = "ble")]
    pub fn ble(&self) -> Option<AsyncBleChannel> {
        allblue_ble::BleChannel::from_channel(&self.core.clone().into_inner()).map(AsyncBleChannel)
    }
    pub fn state(&self) -> crate::ConnectionState {
        self.core.state()
    }
    pub fn disconnect_reason(&self) -> Option<crate::DisconnectReason> {
        self.core.disconnect_reason()
    }
    pub fn max_packet_size(&self) -> usize {
        self.core.max_packet_size()
    }
    pub fn driver_as<T: 'static>(&self) -> Option<&T> {
        self.core.driver_as::<T>()
    }
    pub fn try_read(&self, buf: &mut [u8]) -> Result<usize> {
        self.core.try_read(buf)
    }
    pub fn watch_bytes(&self) -> crate::Watcher {
        self.watch()
    }
    pub fn watch_bytes_with_options(&self, options: crate::WatcherOptions) -> crate::Watcher {
        self.core.watch_bytes_with_options(options)
    }
    pub fn watch_packets_with_options(
        &self,
        options: crate::WatcherOptions,
    ) -> crate::PacketWatcher {
        self.core.watch_packets_with_options(options)
    }
    pub fn watch_packets(&self) -> crate::PacketWatcher {
        self.core.watch_packets()
    }
    pub fn watch(&self) -> crate::Watcher {
        self.core.watch()
    }
    pub fn watch_state(&self) -> crate::StateWatcher {
        self.core.watch_state()
    }

    pub async fn read(
        &self,
        buf: &mut [u8],
        timeout: Option<std::time::Duration>,
    ) -> Result<usize> {
        self.core.read(buf, timeout).await
    }
    pub async fn read_exact(&self, buf: &mut [u8], timeout: std::time::Duration) -> Result<()> {
        self.core.read_exact(buf, timeout).await
    }

    pub async fn write(&self, data: &[u8], mode: WriteMode) -> Result<()> {
        self.core.write(data, mode).await
    }
    pub async fn write_report(
        &self,
        data: &[u8],
        mode: WriteMode,
        on_submitted: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<crate::WriteReport> {
        self.core.write_report(data, mode, on_submitted).await
    }
    pub fn cancel_writes(&self) {
        self.core.cancel_writes()
    }
    pub async fn close(&self) -> Result<()> {
        let ch = self.core.clone().into_inner();
        submit(move || ch.close())?.await
    }

    pub fn clear_read_buffer(&self) -> Result<()> {
        self.core.clear_read_buffer();
        Ok(())
    }
    pub fn set_custom_flow(&self, flow: impl Into<Option<CustomFlowConfig>>) -> Result<()> {
        self.core.set_custom_flow(flow.into())
    }
    pub fn stdio_builder(&self) -> StdIoBuilder {
        Channel(self.core.clone().into_inner()).stdio_builder()
    }
    pub fn stdio(&self) -> StdIoChannel {
        self.stdio_builder().build()
    }
}

impl AsyncRead for AsyncChannel {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.first_byte.is_none() {
            match self.core.try_read(buf) {
                Ok(0) => (),
                result => return Poll::Ready(read_result(result)),
            }
        }
        // While parked the future owns one byte of storage. The caller may
        // supply a different (even smaller) buffer when it polls again.
        let core = self.core.clone();
        let wait = self.first_byte.get_or_insert_with(|| {
            Box::pin(async move {
                let mut first = [0];
                core.read(&mut first, None).await?;
                Ok(first[0])
            })
        });
        let result = ready!(wait.as_mut().poll(cx));
        self.first_byte = None;
        match result {
            Ok(byte) => {
                buf[0] = byte;
                // A disconnect after the first byte is observed on the next read.
                let extra = self.core.try_read(&mut buf[1..]).unwrap_or(0);
                Poll::Ready(Ok(1 + extra))
            }
            Err(err) => Poll::Ready(read_result(Err(err))),
        }
    }
}

impl AsyncWrite for AsyncChannel {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        ready!(self.as_mut().poll_flush(cx))?;
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.closing.is_some() || self.state() == crate::ConnectionState::Disconnected {
            return Poll::Ready(Err(io_error(Error::disconnected())));
        }
        let ch = self.core.clone().into_inner();
        let data = buf.to_vec();
        self.flush = Some(submit(move || ch.write(&data, WriteMode::Default)).map_err(io_error)?);
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Some(task) = &mut self.flush {
            let result = ready!(task.as_mut().poll(cx));
            self.flush = None;
            result.map_err(io_error)?;
        }
        Poll::Ready(Ok(()))
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(self.as_mut().poll_flush(cx))?;
        let task = match &mut self.closing {
            Some(task) => task,
            None => {
                let ch = self.core.clone().into_inner();
                self.closing
                    .insert(submit(move || ch.close()).map_err(io_error)?)
            }
        };
        let result = ready!(task.as_mut().poll(cx));
        self.closing = None;
        Poll::Ready(result.map_err(io_error))
    }
}

#[cfg(feature = "ble")]
pub struct AsyncBleChannel(allblue_ble::BleChannel);
#[cfg(feature = "ble")]
impl AsyncBleChannel {
    pub async fn read_characteristic(
        &self,
        characteristic: allblue_ble::Uuid,
        service: Option<allblue_ble::Uuid>,
        timeout: std::time::Duration,
    ) -> Result<Vec<u8>> {
        let channel = self.0.clone();
        submit(move || channel.read_characteristic(characteristic, service, timeout))?.await
    }
    pub async fn mtu(&self) -> Result<allblue_ble::BleMtu> {
        let channel = self.0.clone();
        submit(move || channel.mtu())?.await
    }
    pub fn profile_info(&self) -> Result<allblue_ble::ResolvedProfile> {
        self.0.profile_info()
    }
    pub fn watch_mtu(&self) -> Result<allblue_ble::BleObserver<allblue_ble::BleMtu>> {
        self.0.watch_mtu()
    }
}
