use crate::{
    ALLBlue, Channel, Endpoint, Error, ErrorCode, OpenControl, OpenRetry, Result, Transport,
};
pub use allblue_core::{AccessOperation, AccessStatus};
use std::time::Duration;

#[cfg(all(
    target_os = "android",
    any(feature = "ble", feature = "classic", feature = "net")
))]
mod android;
mod host;

#[derive(Clone, Copy)]
enum AccessPurpose {
    Query,
    Operation,
}

/// The requested operation owns its endpoint, including one-shot custom driver factories.
pub enum AccessRequest {
    Discover(Transport),
    LocalNetwork,
    Open(Endpoint),
    Select(Endpoint),
    #[cfg(feature = "classic")]
    Pair(crate::classic::ClassicEndpoint),
    #[cfg(feature = "classic")]
    PairWithHandler(
        crate::classic::ClassicEndpoint,
        std::sync::Arc<dyn crate::classic::PairingHandler>,
    ),
}

impl AccessRequest {
    pub fn discover(transport: Transport) -> Self {
        Self::Discover(transport)
    }
    /// Request the host application’s Local Network access without a device target.
    pub fn local_network() -> Self {
        Self::LocalNetwork
    }
    pub fn open(endpoint: impl Into<Endpoint>) -> Self {
        Self::Open(endpoint.into())
    }
    pub fn select(template: impl Into<Endpoint>) -> Self {
        Self::Select(template.into())
    }
    #[cfg(feature = "classic")]
    pub fn pair(endpoint: crate::classic::ClassicEndpoint) -> Self {
        Self::Pair(endpoint)
    }
    #[cfg(feature = "classic")]
    pub fn pair_with_handler(
        endpoint: crate::classic::ClassicEndpoint,
        handler: std::sync::Arc<dyn crate::classic::PairingHandler>,
    ) -> Self {
        Self::PairWithHandler(endpoint, handler)
    }
}

pub struct AccessResult {
    pub status: AccessStatus,
    /// Owned target, present for successful endpoint requests.
    pub endpoint: Option<Endpoint>,
    /// A diagnostic supplied by the backend or transport availability check.
    pub message: Option<String>,
}

impl AccessResult {
    #[doc(hidden)]
    pub fn require(&self, interactive: bool) -> Result<()> {
        self.status
            .require(interactive)
            .map_err(|error| match &self.message {
                Some(message) => Error::new(error.code(), message.clone()),
                None => error,
            })
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct OpenOptions {
    pub interactive: bool,
    pub retry: Option<OpenRetry>,
}

impl ALLBlue {
    pub fn request_access(request: AccessRequest) -> Result<AccessResult> {
        Self::access_with_control(request, true, &OpenControl::new(None)?)
    }

    pub fn access_status(request: AccessRequest) -> Result<AccessResult> {
        Self::access_with_control(request, false, &OpenControl::new(None)?)
    }

    /// The control belongs to the caller, which can cancel it from another thread.
    pub fn access_with_control(
        request: AccessRequest,
        interactive: bool,
        control: &OpenControl,
    ) -> Result<AccessResult> {
        let mut result = prepare(request, interactive, control, AccessPurpose::Query)?;
        if result.status != AccessStatus::Ready {
            result.endpoint = None;
        }
        Ok(result)
    }

    /// Prepare a single discovery source. Wildcard discovery skips network and inaccessible sources.
    #[doc(hidden)]
    pub fn prepare_discovery_source(
        requested: Transport,
        source: Transport,
        interactive: bool,
        control: &OpenControl,
    ) -> Result<bool> {
        if requested == Transport::All && source == Transport::Net {
            return Ok(false);
        }
        let result = prepare(
            AccessRequest::discover(source),
            interactive,
            control,
            AccessPurpose::Operation,
        )?;
        match result.require(interactive) {
            Err(_) if requested == Transport::All => Ok(false),
            other => other.map(|()| true),
        }
    }

    pub fn open_with_options(
        endpoint: impl Into<Endpoint>,
        options: OpenOptions,
    ) -> Result<Channel> {
        Self::open_with_access_control(
            endpoint.into(),
            options.interactive,
            &OpenControl::new(options.retry)?,
        )
    }

    /// Shares a single budget with a caller that started it before authorization.
    pub fn open_with_access_control(
        endpoint: Endpoint,
        interactive: bool,
        control: &OpenControl,
    ) -> Result<Channel> {
        let prepared = prepare_open(endpoint, interactive, control)?;
        Self::open_after_access(prepared, None, interactive, control, true)
    }

    #[cfg(feature = "async")]
    pub fn open_with_options_async(
        endpoint: impl Into<Endpoint>,
        options: OpenOptions,
    ) -> crate::OpenFuture {
        let control = OpenControl::new(options.retry);
        let mut endpoint = endpoint.into();
        let owner = match &mut endpoint {
            #[cfg(feature = "usb")]
            Endpoint::Usb(ep) => crate::open_control::retain_fd(&mut ep.android_fd),
            #[cfg(feature = "serial")]
            Endpoint::Serial(ep) => crate::open_control::retain_fd(&mut ep.android_fd),
            _ => Ok(None::<std::fs::File>),
        };
        Box::pin(async move {
            let control = control?;
            let scope = CancelOnDrop(control.clone());
            let channel = crate::async_channel::open_task(move || {
                let _owner = owner?;
                Self::open_with_access_control(endpoint, options.interactive, &control)
            })
            .await;
            drop(scope);
            channel
        })
    }

    #[cfg(feature = "async")]
    pub async fn request_access_async(request: AccessRequest) -> Result<AccessResult> {
        access_async(request, true).await
    }

    #[cfg(feature = "async")]
    pub async fn access_status_async(request: AccessRequest) -> Result<AccessResult> {
        access_async(request, false).await
    }
}

#[cfg(feature = "async")]
struct CancelOnDrop(OpenControl);
#[cfg(feature = "async")]
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
#[cfg(feature = "async")]
async fn access_async(request: AccessRequest, interactive: bool) -> Result<AccessResult> {
    let control = OpenControl::new(None)?;
    let _scope = CancelOnDrop(control.clone());
    crate::async_channel::submit(move || {
        ALLBlue::access_with_control(request, interactive, &control)
    })?
    .await
}

fn prepare(
    request: AccessRequest,
    interactive: bool,
    control: &OpenControl,
    purpose: AccessPurpose,
) -> Result<AccessResult> {
    let mut target = None;
    let state = (|| {
        control.remaining()?;
        let (op, endpoint) = match request {
            AccessRequest::Discover(t) => return host::discovery(t, interactive, control, purpose),
            AccessRequest::LocalNetwork => {
                crate::check_transport(Transport::Net)?;
                return host::local_network(interactive, control);
            }
            AccessRequest::Open(ep) => (AccessOperation::Open, ep),
            AccessRequest::Select(ep) => (AccessOperation::Select, ep),
            #[cfg(feature = "classic")]
            AccessRequest::Pair(ep) => (AccessOperation::Pair, ep.into()),
            #[cfg(feature = "classic")]
            AccessRequest::PairWithHandler(mut ep, handler) => {
                crate::check_transport(Transport::Classic)?;
                let state = host::classic(
                    &mut ep,
                    AccessOperation::Pair,
                    interactive,
                    control,
                    Some(handler.as_ref()),
                )?;
                target = Some(ep.into());
                return Ok(state);
            }
        };
        let mut endpoint = endpoint;
        let status = host::endpoint(&mut endpoint, op, interactive, control, purpose)?;
        target = Some(endpoint);
        Ok(status)
    })()
    .and_then(|status| control.remaining().map(|_| status));
    let (status, message) = match state {
        Ok(status) => (status, None),
        Err(error) => {
            let message =
                (error.code() == ErrorCode::Unsupported).then(|| error.message().to_owned());
            (AccessStatus::from_host_error(error, interactive)?, message)
        }
    };
    Ok(AccessResult {
        status,
        endpoint: target,
        message,
    })
}

pub(crate) fn prepare_open(
    endpoint: Endpoint,
    interactive: bool,
    control: &OpenControl,
) -> Result<Endpoint> {
    let result = prepare(
        AccessRequest::Open(endpoint),
        interactive,
        control,
        AccessPurpose::Operation,
    )?;
    result.require(interactive)?;
    result
        .endpoint
        .ok_or_else(|| Error::new(ErrorCode::Internal, "Missing prepared endpoint"))
}
