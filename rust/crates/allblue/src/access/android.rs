use super::*;
use allblue_pal::android_access::{begin, Response};
use std::time::Instant;

#[cfg(feature = "net")]
pub(super) fn local_network(interactive: bool, control: &OpenControl) -> Result<AccessStatus> {
    if !allblue_pal::android_access::is_local_network_registered() {
        return Ok(AccessStatus::Unsupported);
    }
    access(
        AccessOperation::LocalNetwork,
        Transport::Net,
        "",
        interactive,
        control,
    )
}

#[cfg(any(feature = "ble", feature = "classic"))]
pub(super) fn bluetooth(
    op: AccessOperation,
    t: Transport,
    target: &str,
    interactive: bool,
    control: &OpenControl,
) -> Result<AccessStatus> {
    access(op, t, target, interactive, control)
}

fn access(
    op: AccessOperation,
    t: Transport,
    target: &str,
    interactive: bool,
    control: &OpenControl,
) -> Result<AccessStatus> {
    let fail = |e: allblue_pal::PalError| Error::new(ErrorCode::Io, e.to_string());
    let state = match begin(op as i32, t as i32, target, interactive).map_err(fail)? {
        Response::Done(n) => n,
        Response::Waiting(ticket) => {
            let start = Instant::now();
            loop {
                let left = Duration::from_secs(30)
                    .checked_sub(start.elapsed())
                    .ok_or_else(Error::timeout)?;
                let budget = control.remaining()?.map_or(left, |time| time.min(left));
                let ms = budget.as_millis().clamp(1, 50) as i32;
                if let Some(n) = ticket.poll(ms).map_err(fail)? {
                    break n;
                }
            }
        }
    };
    Ok(match state {
        0 => AccessStatus::Ready,
        1 => AccessStatus::PermissionNeeded,
        4 => AccessStatus::PoweredOff,
        5 => AccessStatus::Denied,
        6 => AccessStatus::Unsupported,
        7 => AccessStatus::RequiresOperation,
        8 => AccessStatus::Unknown,
        9 => AccessStatus::Cancelled,
        11 => AccessStatus::MissingConfiguration,
        12 => AccessStatus::Unavailable,
        _ => {
            return Err(Error::new(
                ErrorCode::Internal,
                "Invalid Android access state",
            ))
        }
    })
}
