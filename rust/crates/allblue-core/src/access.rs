use crate::{Error, ErrorCode, Result};

/// The operation for which a host checks or requests access.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum AccessOperation {
    Discover = 1,
    Open = 2,
    Select = 3,
    Pair = 4,
    LocalNetwork = 5,
}

/// A host observation. Status queries never start an operating-system interaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum AccessStatus {
    Ready = 0,
    PermissionNeeded = 1,
    SelectionNeeded = 2,
    PairingNeeded = 3,
    PoweredOff = 4,
    Denied = 5,
    Unsupported = 6,
    RequiresOperation = 7,
    Unknown = 8,
    Cancelled = 9,
    Timeout = 10,
    MissingConfiguration = 11,
    Unavailable = 12,
}

impl AccessStatus {
    /// Allow a real, user-initiated operation to trigger operation-bound consent.
    /// A prerequisite requiring a separate permission, chooser or pairing step
    /// must first be handled by the host access provider.
    pub fn require(self, interactive: bool) -> Result<()> {
        let (code, message) = match self {
            Self::Ready => return Ok(()),
            Self::RequiresOperation if interactive => return Ok(()),
            Self::RequiresOperation => (ErrorCode::Permission, "User-initiated operation required"),
            Self::PermissionNeeded => (ErrorCode::Permission, "Permission required"),
            Self::SelectionNeeded => (ErrorCode::Permission, "Device selection required"),
            Self::PairingNeeded => (ErrorCode::Permission, "Device pairing required"),
            Self::Denied => (ErrorCode::Permission, "Access denied"),
            Self::MissingConfiguration => {
                (ErrorCode::Permission, "Missing application configuration")
            }
            Self::PoweredOff => (ErrorCode::Disconnected, "Adapter powered off"),
            Self::Unavailable => (ErrorCode::NotFound, "Device or host unavailable"),
            Self::Unsupported => (ErrorCode::Unsupported, "Access operation unsupported"),
            Self::Unknown => (ErrorCode::Io, "Host access status unknown"),
            Self::Cancelled => (ErrorCode::Cancelled, "Access request cancelled"),
            Self::Timeout => (ErrorCode::Timeout, "Access request timed out"),
        };
        Err(Error::new(code, message))
    }

    /// Convert expected host failures to access outcomes, preserving unexpected
    /// errors and their platform diagnostics.
    pub fn from_host_error(error: Error, interactive: bool) -> Result<Self> {
        Ok(match error.code() {
            ErrorCode::Permission if interactive => Self::Denied,
            ErrorCode::Permission => Self::PermissionNeeded,
            ErrorCode::NotFound | ErrorCode::Disconnected => Self::Unavailable,
            ErrorCode::Unsupported => Self::Unsupported,
            ErrorCode::Timeout => Self::Timeout,
            ErrorCode::Cancelled => Self::Cancelled,
            _ => return Err(error),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ready_or_operation_bound_consent_can_proceed() {
        assert!(AccessStatus::Ready.require(false).is_ok());
        assert!(AccessStatus::RequiresOperation.require(false).is_err());
        assert!(AccessStatus::RequiresOperation.require(true).is_ok());
        for status in [
            AccessStatus::SelectionNeeded,
            AccessStatus::PermissionNeeded,
            AccessStatus::PairingNeeded,
            AccessStatus::Unknown,
            AccessStatus::Denied,
            AccessStatus::Unavailable,
            AccessStatus::PoweredOff,
            AccessStatus::Unsupported,
            AccessStatus::MissingConfiguration,
            AccessStatus::Cancelled,
            AccessStatus::Timeout,
        ] {
            assert!(status.require(false).is_err());
            assert!(status.require(true).is_err());
        }
    }

    #[test]
    fn permission_failure_distinguishes_silent_check_from_prompt_denial() -> Result<()> {
        let error = Error::new(ErrorCode::Permission, "host permission missing");
        assert_eq!(
            AccessStatus::from_host_error(error.clone(), false)?,
            AccessStatus::PermissionNeeded
        );
        assert_eq!(
            AccessStatus::from_host_error(error, true)?,
            AccessStatus::Denied
        );
        let error = Error::new(ErrorCode::InvalidArg, "invalid target");
        assert!(AccessStatus::from_host_error(error, true).is_err());
        Ok(())
    }
}
