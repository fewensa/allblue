use crate::{
    ALLBlue, Channel, Endpoint, Error, ErrorCode, OpenControl, OpenRetry, Result, Transport,
};
pub use allblue_core::{AccessOperation, AccessStatus};
use std::time::Duration;

mod host;

/// The requested operation owns its endpoint, including one-shot custom driver factories.
pub enum AccessRequest {
    Discover(Transport),
    Open(Endpoint),
    Select(Endpoint),
    #[cfg(feature = "classic")]
    Pair(crate::classic::ClassicEndpoint),
}

impl AccessRequest {
    pub fn discover(transport: Transport) -> Self {
        Self::Discover(transport)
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
}

pub struct AccessResult {
    pub status: AccessStatus,
    /// Owned target, present for successful endpoint requests.
    pub endpoint: Option<Endpoint>,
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
        let (status, target) = prepare(request, interactive, control)?;
        Ok(AccessResult {
            status,
            endpoint: target.filter(|_| status == AccessStatus::Ready),
        })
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
        Self::open_prepared_with_control(prepare_open(endpoint, interactive, control)?, control)
    }

    #[cfg(feature = "async")]
    pub fn open_with_options_async(
        endpoint: impl Into<Endpoint>,
        options: OpenOptions,
    ) -> crate::OpenFuture {
        let control = OpenControl::new(options.retry);
        let endpoint = endpoint.into();
        Box::pin(async move {
            let control = control?;
            let scope = CancelOnDrop(control.clone());
            let channel = crate::async_channel::open_task(move || {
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
) -> Result<(AccessStatus, Option<Endpoint>)> {
    let mut target = None;
    let state = (|| {
        let budget = control.remaining()?;
        let (op, endpoint) = match request {
            AccessRequest::Discover(t) => return host::discovery(t),
            AccessRequest::Open(ep) => (AccessOperation::Open, ep),
            AccessRequest::Select(ep) => (AccessOperation::Select, ep),
            #[cfg(feature = "classic")]
            AccessRequest::Pair(ep) => (AccessOperation::Pair, ep.into()),
        };
        let mut endpoint = endpoint;
        let status = host::endpoint(&mut endpoint, op, interactive, budget)?;
        target = Some(endpoint);
        Ok(status)
    })()
    .and_then(|status| control.remaining().map(|_| status));
    let state = match state {
        Ok(status) => status,
        Err(error) => AccessStatus::from_host_error(error, interactive)?,
    };
    Ok((state, target))
}

pub(crate) fn prepare_open(
    endpoint: Endpoint,
    interactive: bool,
    control: &OpenControl,
) -> Result<Endpoint> {
    let (state, target) = prepare(AccessRequest::Open(endpoint), interactive, control)?;
    state.require(interactive)?;
    target.ok_or_else(|| Error::new(ErrorCode::Internal, "Missing prepared endpoint"))
}
