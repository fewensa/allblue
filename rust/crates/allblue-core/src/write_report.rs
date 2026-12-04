use crate::{Error, ErrorCode, Result};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

/// What a successful packet return establishes. None of these levels promises
/// that the peer application has acted on the message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum WriteConfirmation {
    #[default]
    DriverAccepted = 0,
    OsAccepted = 1,
    PeerAcknowledged = 2,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WriteCapabilities {
    pub confirmation: WriteConfirmation,
    pub observes_submission: bool,
    pub datagram: bool,
}

/// Shared by writes admitted between two calls to cancel_writes().
#[derive(Clone, Debug, Default)]
pub struct WriteCancellation(Arc<OnceLock<Instant>>);

impl WriteCancellation {
    pub fn check(&self) -> Result<()> {
        self.check_at(Instant::now())
    }

    pub fn check_at(&self, at: Instant) -> Result<()> {
        if self.0.get().is_some_and(|t| *t <= at) {
            Err(Error::cancelled("Channel writes cancelled"))
        } else {
            Ok(())
        }
    }

    pub(crate) fn cancel(&self) {
        self.0.get_or_init(Instant::now);
    }
}

/// A one-use write admitted before scheduling a worker. It stays bound to
/// the channel and cutoff captured at admission, even if execution is delayed.
pub struct PreparedWrite {
    channel: crate::Channel,
    cancellation: WriteCancellation,
}

impl crate::Channel {
    pub fn prepare_write(&self) -> PreparedWrite {
        PreparedWrite {
            channel: self.clone(),
            cancellation: self.shared().write_ticket(),
        }
    }
}

pub type TrackedPacketWriter<'a> =
    dyn Fn(&[u8], &WriteCancellation, &(dyn Fn() + Sync)) -> Result<usize> + 'a;

impl PreparedWrite {
    /// Use a transport-selected target while preserving this admission and all channel pacing.
    pub fn execute_using(
        self,
        data: &[u8],
        mode: crate::WriteMode,
        capabilities: WriteCapabilities,
        send: &TrackedPacketWriter<'_>,
        submitted: Option<&(dyn Fn() + Sync)>,
    ) -> WriteReport {
        self.channel.shared().perform_write(
            data,
            mode,
            self.cancellation,
            None,
            Some(crate::channel::PacketOverride::Tracked(capabilities, send)),
            submitted,
        )
    }

    pub fn channel(&self) -> &crate::Channel {
        &self.channel
    }

    pub fn execute(
        self,
        data: &[u8],
        mode: crate::WriteMode,
        submitted: Option<&(dyn Fn() + Sync)>,
    ) -> WriteReport {
        self.channel
            .shared()
            .tracked_write(data, mode, self.cancellation, submitted)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum WriteOutcome {
    Success = 0,
    Failure = 1,
    Cancelled = 2,
}

#[derive(Debug, Clone)]
pub struct WriteReport {
    pub outcome: WriteOutcome,
    pub confirmation: WriteConfirmation,
    pub confirmed_bytes: usize,
    /// Submitted bytes with unknown delivery. None if submission was ambiguous.
    pub submitted_unknown_bytes: Option<usize>,
    /// Bytes known never to have been submitted, even on an opaque failure.
    pub unsubmitted_bytes: usize,
    pub observes_submission: bool,
    pub error: Option<Error>,
}

impl WriteReport {
    pub(crate) fn new(len: usize, capabilities: WriteCapabilities) -> Self {
        Self {
            outcome: WriteOutcome::Success,
            confirmation: capabilities.confirmation,
            confirmed_bytes: 0,
            submitted_unknown_bytes: Some(0),
            unsubmitted_bytes: len,
            observes_submission: capabilities.observes_submission,
            error: None,
        }
    }

    pub(crate) fn finish(mut self, result: Result<()>) -> Self {
        if let Err(error) = result {
            self.outcome = if error.code() == ErrorCode::Cancelled {
                WriteOutcome::Cancelled
            } else {
                WriteOutcome::Failure
            };
            self.error = Some(error);
        }
        self
    }
}
