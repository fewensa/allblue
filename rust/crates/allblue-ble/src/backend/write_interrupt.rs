use allblue_core::{Result, WriteCancellation, WriteControl};
use std::time::{Duration, Instant};

pub(crate) fn capabilities(property: crate::WritePropertyMode) -> allblue_core::WriteCapabilities {
    use allblue_core::{WriteCapabilities, WriteConfirmation};
    WriteCapabilities {
        confirmation: if property == crate::WritePropertyMode::WithResponse {
            WriteConfirmation::PeerAcknowledged
        } else {
            WriteConfirmation::OsAccepted
        },
        observes_submission: true,
        datagram: false,
    }
}

#[derive(Clone)]
pub(crate) enum Interrupt {
    Deadline(WriteControl),
    Channel(WriteCancellation),
}
impl Interrupt {
    pub fn check(&self) -> Result<()> {
        self.check_at(Instant::now())
    }
    pub fn check_at(&self, at: Instant) -> Result<()> {
        match self {
            Self::Deadline(control) => control.check_at(at),
            Self::Channel(cutoff) => cutoff.check_at(at),
        }
    }
    pub fn wait_slice(&self) -> Duration {
        match self {
            Self::Deadline(control) => control.wait_slice(),
            Self::Channel(_) => Duration::from_millis(5),
        }
    }
}
