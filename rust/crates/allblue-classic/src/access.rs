//! Classic host preparation used by the shared ALLBlue access dispatcher.
use crate::ClassicEndpoint;
use allblue_core::{AccessOperation, AccessStatus, Error, ErrorCode, Result};
use std::time::Duration;

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod bluez;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod bluez_agent;
#[cfg(windows)]
mod winrt;
#[cfg(windows)]
use winrt::prepare as platform;

/// The host issues a challenge only for the peer of the current Pair operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PairingChallenge<'a> {
    RequestPin,
    Confirm { passkey: Option<u32> },
    DisplayPin(&'a str),
}

pub enum PairingResponse {
    Pin(String),
    Accept,
    Reject,
}

pub trait PairingHandler: Send + Sync {
    fn respond(&self, device_id: &str, challenge: PairingChallenge<'_>) -> Result<PairingResponse>;
}

pub fn prepare(
    operation: AccessOperation,
    endpoint: Option<&ClassicEndpoint>,
    interactive: bool,
    remaining: &dyn Fn() -> Result<Duration>,
    handler: Option<&dyn PairingHandler>,
) -> Result<(AccessStatus, Option<ClassicEndpoint>)> {
    if matches!(operation, AccessOperation::Open | AccessOperation::Pair) && endpoint.is_none() {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Classic access requires a target endpoint",
        ));
    }
    let bounded = || {
        let duration = remaining()?;
        if duration.is_zero() {
            return Err(Error::timeout());
        }
        Ok(duration)
    };
    let status = bounded()
        .and_then(|_| platform(operation, endpoint, interactive, &bounded, handler))
        .or_else(|e| AccessStatus::from_host_error(e, interactive))?;
    Ok((status, None))
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
use bluez::prepare as platform;

#[cfg(target_os = "android")]
fn platform(
    operation: AccessOperation,
    endpoint: Option<&ClassicEndpoint>,
    interactive: bool,
    remaining: &dyn Fn() -> Result<Duration>,
    handler: Option<&dyn PairingHandler>,
) -> Result<AccessStatus> {
    if operation == AccessOperation::Select || handler.is_some() {
        return Ok(AccessStatus::Unsupported);
    }
    let target = endpoint.filter(|ep| {
        operation == AccessOperation::Pair || operation == AccessOperation::Open && ep.secure
    });
    crate::backend::android_jni::prepare_pairing(
        target.map(|ep| ep.device_id.as_str()),
        interactive,
        remaining()?,
    )
}

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_vendor = "apple")]
use apple::prepare as platform;
#[cfg(target_os = "macos")]
mod macos_pair;
#[cfg(not(any(
    target_vendor = "apple",
    windows,
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "android",
    target_env = "ohos"
)))]
fn platform(
    _: AccessOperation,
    _: Option<&ClassicEndpoint>,
    _: bool,
    _: &dyn Fn() -> Result<Duration>,
    _: Option<&dyn PairingHandler>,
) -> Result<AccessStatus> {
    Ok(AccessStatus::Unsupported)
}

#[cfg(target_env = "ohos")]
fn platform(
    operation: AccessOperation,
    endpoint: Option<&ClassicEndpoint>,
    interactive: bool,
    remaining: &dyn Fn() -> Result<Duration>,
    handler: Option<&dyn PairingHandler>,
) -> Result<AccessStatus> {
    if handler.is_some() {
        return Ok(AccessStatus::Unsupported);
    }
    let id = endpoint.map_or("", |ep| ep.device_id.as_str());
    let status = allblue_core::ohos::access(2, operation, id, interactive, remaining()?)?;
    let pair = operation == AccessOperation::Pair
        || endpoint.is_some_and(|ep| ep.secure && status == AccessStatus::PairingNeeded);
    if interactive && pair && matches!(status, AccessStatus::Ready | AccessStatus::PairingNeeded) {
        crate::backend::ohos::pair(id, remaining()?)?;
        return Ok(AccessStatus::Ready);
    }
    Ok(status)
}
