use crate::{ALLBlue, Channel, Endpoint, OpenControl, Result};
use std::time::Duration;

type Attempt = Box<dyn FnMut(Option<Duration>) -> Result<Channel> + Send>;

impl ALLBlue {
    /// Open an already authorized target under the deadline established before preparation.
    pub fn open_prepared_with_control(
        endpoint: impl Into<Endpoint>,
        control: &OpenControl,
    ) -> Result<Channel> {
        control.remaining()?;
        let endpoint = endpoint.into();
        endpoint.check_transport()?;
        #[cfg(feature = "net")]
        match endpoint {
            Endpoint::Tcp(ep) if ep.wifi.is_some() => {
                return crate::net::TcpChannelDriver::open_with_control(
                    ep,
                    Default::default(),
                    false,
                    control,
                )
                .map(Channel)
            }
            Endpoint::Udp(ep) if ep.wifi.is_some() => {
                return crate::net::UdpChannelDriver::open_with_control(
                    ep,
                    Default::default(),
                    false,
                    control,
                )
                .map(Channel)
            }
            _ => {}
        }
        let (repeatable, attempt) = prepare(endpoint)?;
        control.run(repeatable, attempt)
    }

    #[cfg(feature = "async")]
    pub fn open_prepared_with_control_async(
        endpoint: impl Into<Endpoint>,
        control: OpenControl,
    ) -> crate::OpenFuture {
        // Retain descriptors while the caller still owns them, before scheduling.
        let endpoint = endpoint.into();
        #[cfg(feature = "net")]
        if matches!(&endpoint, Endpoint::Tcp(ep) if ep.wifi.is_some())
            || matches!(&endpoint, Endpoint::Udp(ep) if ep.wifi.is_some())
        {
            let mut cancel = CancelOnDrop(Some(control.clone()));
            return Box::pin(async move {
                let result = crate::async_channel::open_task(move || {
                    Self::open_prepared_with_control(endpoint, &control)
                })
                .await;
                cancel.0.take();
                result
            });
        }
        let prepared = control.remaining().and_then(|_| prepare(endpoint));
        let mut cancel = CancelOnDrop(Some(control.clone()));
        Box::pin(async move {
            let result = crate::async_channel::open_task(move || {
                let (repeatable, attempt) = prepared?;
                control.run(repeatable, attempt)
            })
            .await;
            cancel.0.take();
            result
        })
    }
}

#[cfg(feature = "async")]
struct CancelOnDrop(Option<OpenControl>);
#[cfg(feature = "async")]
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(control) = &self.0 {
            control.cancel();
        }
    }
}

impl From<Channel> for allblue_core::Channel {
    fn from(channel: Channel) -> Self {
        channel.0
    }
}

#[cfg(any(feature = "ble", feature = "classic", feature = "usb", feature = "net"))]
fn limit(timeout: Duration, budget: Option<Duration>) -> Duration {
    budget.map_or(timeout, |remaining| remaining.min(timeout))
}

#[cfg(all(
    any(feature = "usb", feature = "serial"),
    any(not(target_os = "ios"), feature = "async")
))]
pub(crate) fn retain_fd(fd: &mut Option<i32>) -> Result<Option<std::fs::File>> {
    let Some(raw) = *fd else { return Ok(None) };
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "android"
    ))]
    {
        #[cfg(not(feature = "usb"))]
        use allblue_serial::duplicate_descriptor;
        #[cfg(feature = "usb")]
        use allblue_usb::backend::android_fd::duplicate_descriptor;
        use std::os::fd::AsRawFd;
        let file = duplicate_descriptor(raw)?;
        *fd = Some(file.as_raw_fd());
        Ok(Some(file))
    }
    #[cfg(not(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "android"
    )))]
    {
        let _ = raw;
        Err(crate::Error::new(
            crate::ErrorCode::Unsupported,
            "Android file descriptors are not supported on this OS",
        ))
    }
}

fn prepare(endpoint: Endpoint) -> Result<(bool, Attempt)> {
    let repeatable = !matches!(endpoint, Endpoint::Custom(_));
    let attempt: Attempt = match endpoint {
        #[cfg(feature = "ble")]
        Endpoint::Ble(ep) => Box::new(move |budget| {
            let mut ep = ep.clone();
            ep.connect_timeout = limit(ep.connect_timeout, budget);
            ALLBlue::open_endpoint(ep.into(), None)
        }),
        #[cfg(feature = "classic")]
        Endpoint::Classic(ep) => Box::new(move |budget| {
            let mut ep = ep.clone();
            ep.connect_timeout = limit(ep.connect_timeout, budget);
            ALLBlue::open_endpoint(ep.into(), None)
        }),
        #[cfg(all(feature = "usb", target_os = "ios"))]
        Endpoint::Usb(_) => {
            crate::check_transport(crate::Transport::Usb)?;
            return Err(crate::Error::new(
                crate::ErrorCode::Internal,
                "Missing transport backend",
            ));
        }
        #[cfg(all(feature = "usb", not(target_os = "ios")))]
        Endpoint::Usb(mut ep) => {
            let owner = retain_fd(&mut ep.android_fd)?;
            Box::new(move |budget| {
                let _keep_alive = &owner;
                let mut ep = ep.clone();
                ep.open_timeout = limit(ep.open_timeout, budget);
                ALLBlue::open_endpoint(ep.into(), None)
            })
        }
        #[cfg(all(feature = "serial", target_os = "ios"))]
        Endpoint::Serial(_) => {
            crate::check_transport(crate::Transport::Serial)?;
            return Err(crate::Error::new(
                crate::ErrorCode::Internal,
                "Missing transport backend",
            ));
        }
        #[cfg(all(feature = "serial", target_env = "ohos"))]
        Endpoint::Serial(ep) => Box::new(move |budget| {
            allblue_serial::backend::ohos::open(ep.0.clone(), budget).map(crate::Channel)
        }),
        #[cfg(all(feature = "serial", not(any(target_os = "ios", target_env = "ohos"))))]
        Endpoint::Serial(mut ep) => {
            let owner = retain_fd(&mut ep.android_fd)?;
            Box::new(move |_| {
                let _keep_alive = &owner;
                ALLBlue::open_endpoint(ep.clone().into(), None)
            })
        }
        #[cfg(feature = "net")]
        Endpoint::Tcp(ep) => Box::new(move |budget| {
            let mut ep = ep.clone();
            ep.connect_timeout = limit(ep.connect_timeout, budget);
            ALLBlue::open_endpoint(ep.into(), None)
        }),
        #[cfg(feature = "net")]
        Endpoint::Udp(ep) => Box::new(move |_| ALLBlue::open_endpoint(ep.clone().into(), None)),
        Endpoint::Custom(factory) => {
            let mut factory = Some(factory);
            Box::new(move |_| {
                let factory = factory.take().ok_or_else(|| {
                    crate::Error::new(
                        crate::ErrorCode::Internal,
                        "Custom endpoint already consumed",
                    )
                })?;
                ALLBlue::open_endpoint(Endpoint::Custom(factory), None)
            })
        }
    };
    Ok((repeatable, attempt))
}
