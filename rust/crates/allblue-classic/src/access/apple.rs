use super::*;
use crate::backend::apple_ea::{accessory_snapshot, protocol, select_protocol, validate_protocol};

pub(super) fn prepare(
    operation: AccessOperation,
    ep: Option<&ClassicEndpoint>,
    interactive: bool,
    remaining: &dyn Fn() -> Result<Duration>,
    handler: Option<&dyn PairingHandler>,
) -> Result<AccessStatus> {
    #[cfg(target_os = "macos")]
    if operation != AccessOperation::Select && !ep.is_some_and(|e| e.mfi_protocol.is_some()) {
        return super::macos_pair::prepare(operation, ep, interactive, remaining, handler);
    }
    if handler.is_some() {
        return Ok(AccessStatus::Unsupported);
    }
    let declared = protocol::declared();
    let requested = ep.and_then(|e| e.mfi_protocol.as_deref());
    if let Err(e) = validate_protocol(requested, &declared) {
        return if e.code() == ErrorCode::Permission {
            Ok(AccessStatus::MissingConfiguration)
        } else {
            Err(e)
        };
    }
    if operation == AccessOperation::Discover {
        return Ok(AccessStatus::Ready);
    }
    let status = || -> Result<AccessStatus> {
        if let Some(ep) = ep {
            if let Some(a) = accessory_snapshot()
                .into_iter()
                .find(|a| a.id == ep.device_id)
            {
                select_protocol(requested, &a.detail.mfi_protocols, &declared)?;
                return Ok(AccessStatus::Ready);
            }
        }
        Ok(AccessStatus::SelectionNeeded)
    };
    let before = status()?;
    if before == AccessStatus::Ready || !interactive {
        return Ok(before);
    }
    crate::accessory::show_accessory_picker_with_timeout(remaining()?)?;
    // Picker completion does not identify a unique accessory. Re-check the caller's
    // exact target, or ask the app to choose from the refreshed connected snapshot.
    status()
}
