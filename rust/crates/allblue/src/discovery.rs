use crate::{native, ALLBlueDevice, Error, ErrorCode, Result, Transport};
use allblue_core::{DiscoveryBackend, DiscoverySink};
use std::sync::Arc;

#[derive(Clone)]
pub struct DeviceFilter(Arc<dyn Fn(&ALLBlueDevice) -> bool + Send + Sync>);

impl DeviceFilter {
    pub fn new(predicate: impl Fn(&ALLBlueDevice) -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(predicate))
    }
}

const ENABLED: &[Transport] = &[
    #[cfg(feature = "ble")]
    Transport::Ble,
    #[cfg(feature = "classic")]
    Transport::Classic,
    #[cfg(feature = "usb")]
    Transport::Usb,
    #[cfg(feature = "serial")]
    Transport::Serial,
];

fn unavailable(kind: Transport, err: &Error) -> bool {
    if matches!(err.code(), ErrorCode::Unsupported | ErrorCode::NotFound) {
        return true;
    }
    // Some Bluetooth backends expose a missing system bus or radio as an I/O error.
    let msg = err.message();
    matches!(kind, Transport::Classic | Transport::Ble)
        && err.code() == ErrorCode::Io
        && (msg.contains("Bluetooth adapter is powered off")
            || msg.contains("org.freedesktop.DBus.Error.ServiceUnknown")
            || msg.contains("org.freedesktop.DBus.Error.NameHasNoOwner")
            || msg.contains("org.bluez was not provided")
            || (msg.contains("socket")
                && (msg.contains("No such file or directory")
                    || msg.contains("Connection refused"))))
}

fn visit<T>(
    kind: Transport,
    mut operation: impl FnMut(Transport) -> Result<T>,
    mut accept: impl FnMut(T),
) -> Result<()> {
    if kind != Transport::All {
        accept(operation(kind)?);
        return Ok(());
    }
    for &source in ENABLED {
        match operation(source) {
            Ok(value) => accept(value),
            Err(err) if unavailable(source, &err) => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

pub(crate) fn devices(
    kind: Transport,
    filter: Option<&dyn Fn(&ALLBlueDevice) -> bool>,
) -> Result<Vec<ALLBlueDevice>> {
    snapshots(kind, filter, native::snapshot)
}
fn snapshots(
    kind: Transport,
    filter: Option<&dyn Fn(&ALLBlueDevice) -> bool>,
    source: impl FnMut(Transport) -> Result<Vec<ALLBlueDevice>>,
) -> Result<Vec<ALLBlueDevice>> {
    let mut devices = Vec::new();
    visit(kind, source, |items| {
        devices.extend(items.into_iter().filter(|d| filter.is_none_or(|f| f(d))))
    })?;
    Ok(devices)
}

struct FilteredSink {
    inner: Arc<dyn DiscoverySink>,
    filter: Option<DeviceFilter>,
    single_transport: bool,
}
impl DiscoverySink for FilteredSink {
    fn complete(&self) {
        if self.single_transport {
            self.inner.complete();
        }
    }
    fn push_device(&self, device: ALLBlueDevice) {
        if self.filter.as_ref().is_none_or(|f| (f.0)(&device)) {
            self.inner.push_device(device);
        }
    }
    fn report_error(&self, err: Error) {
        self.inner.report_error(err);
    }
}

// A partially constructed group owns the same teardown as a running scan.
#[derive(Default)]
struct Scans(Vec<Box<dyn DiscoveryBackend>>);
impl Drop for Scans {
    fn drop(&mut self) {
        for scan in &self.0 {
            scan.stop();
        }
    }
}
struct StopGroup(std::sync::Mutex<Option<Scans>>);
impl DiscoveryBackend for StopGroup {
    fn stop(&self) {
        let scans = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(scans);
    }
}

/// A bounded queue shared by the active scans. Closing or dropping it stops every scan.
pub struct DeviceWatcher(allblue_core::DeviceWatcher);
impl DeviceWatcher {
    pub fn close(&self) {
        self.0.close();
    }
    pub fn stop(&self) {
        self.close();
    }
    pub fn try_next(&self) -> Result<Option<ALLBlueDevice>> {
        self.0.try_next()
    }
}
impl Iterator for DeviceWatcher {
    type Item = ALLBlueDevice;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next()
    }
}
#[cfg(feature = "async")]
impl futures_core::Stream for DeviceWatcher {
    type Item = ALLBlueDevice;
    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        std::pin::Pin::new(&mut self.0).poll_next(cx)
    }
}

pub enum DiscoveryRequest {
    Transport(Transport),
    #[cfg(feature = "net")]
    Net(crate::net::NetDiscoveryConfig),
}
impl From<Transport> for DiscoveryRequest {
    fn from(t: Transport) -> Self {
        Self::Transport(t)
    }
}
#[cfg(feature = "net")]
impl From<crate::net::NetDiscoveryConfig> for DiscoveryRequest {
    fn from(n: crate::net::NetDiscoveryConfig) -> Self {
        Self::Net(n)
    }
}

pub(crate) fn request_with_access(
    request: DiscoveryRequest,
    filter: Option<DeviceFilter>,
    interactive: bool,
) -> Result<DeviceWatcher> {
    match request {
        DiscoveryRequest::Transport(t) => watch(t, filter, |source, sink| {
            let state = crate::ALLBlue::access_with_control(
                crate::AccessRequest::discover(source),
                interactive,
                &crate::OpenControl::new(None)?,
            )?
            .status;
            if t == Transport::All
                && state != crate::AccessStatus::Ready
                && !(interactive && state == crate::AccessStatus::RequiresOperation)
            {
                return Err(native::unsupported());
            }
            state.require(interactive)?;
            native::scan(source, sink)
        }),
        #[cfg(feature = "net")]
        DiscoveryRequest::Net(cfg) => watch(Transport::Net, None, |_, sink| {
            crate::ALLBlue::access_with_control(
                crate::AccessRequest::discover(Transport::Net),
                interactive,
                &crate::OpenControl::new(None)?,
            )?
            .status
            .require(interactive)?;
            crate::net::NetDiscoveryProvider::start_filtered(
                cfg.clone(),
                sink,
                filter.as_ref().map(|f| f.0.clone()),
            )
        }),
    }
}

fn watch(
    kind: Transport,
    filter: Option<DeviceFilter>,
    mut start: impl FnMut(Transport, Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>>,
) -> Result<DeviceWatcher> {
    let mut empty = false;
    let watcher = allblue_core::DeviceWatcher::open(256, None, |sink| {
        let sink: Arc<dyn DiscoverySink> = Arc::new(FilteredSink {
            inner: sink,
            filter,
            single_transport: kind != Transport::All,
        });
        let mut scans = Scans::default();
        visit(
            kind,
            |source| start(source, sink.clone()),
            |scan| scans.0.push(scan),
        )?;
        empty = scans.0.is_empty();
        Ok(Box::new(StopGroup(std::sync::Mutex::new(Some(scans)))))
    })?;
    if empty {
        watcher.close();
    }
    Ok(DeviceWatcher(watcher))
}

#[cfg(test)]
#[path = "../tests/unit/discovery_group.rs"]
mod tests;
