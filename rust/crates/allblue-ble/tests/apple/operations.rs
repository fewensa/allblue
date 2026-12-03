#![allow(clippy::unwrap_used)]

use super::{
    read::{Action, Reads},
    write::{Completion, Write, Writes},
};
use crate::{BleReadOperation, BleReadPolicy};
use allblue_core::{Error, ErrorCode, WriteControl};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

fn read_handle() -> (
    mpsc::Sender<allblue_core::Result<Vec<u8>>>,
    BleReadOperation,
) {
    let (tx, rx) = mpsc::channel();
    (tx, BleReadOperation::from_receiver(rx))
}

fn matching() -> Option<BleReadPolicy> {
    Some(BleReadPolicy::MatchResponsePrefix(vec![42]))
}

fn deliver_read(action: Action) {
    match action {
        Action::Complete(reply, result) => {
            let _ = reply.send(result);
        }
        action => panic!("expected read completion, got {action:?}"),
    }
}

#[test]
fn matching_read_keeps_notifications_and_survives_multiple_wait_slices() {
    let mut reads = Reads::default();
    let (reply, handle) = read_handle();
    assert!(matches!(
        reads.begin(1, true, matching(), reply),
        Ok(Action::Read)
    ));
    assert_eq!(handle.wait(Duration::ZERO).unwrap(), None);
    assert!(matches!(
        reads.value(1, Ok(vec![7])),
        Action::Notification(Ok(bytes)) if bytes == [7]
    ));
    assert!(matches!(
        reads.value(1, Err(Error::new(ErrorCode::Io, "ambiguous callback"))),
        Action::Notification(Err(_))
    ));
    assert_eq!(handle.wait(Duration::ZERO).unwrap(), None);
    deliver_read(reads.value(1, Ok(vec![42, 17])));
    assert_eq!(handle.wait(Duration::ZERO).unwrap(), Some(vec![42, 17]));
    assert!(matches!(
        reads.value(1, Ok(vec![8])),
        Action::Notification(Ok(bytes)) if bytes == [8]
    ));
}

#[test]
fn subscribed_read_without_discriminator_does_not_change_subscription() {
    let mut reads = Reads::default();
    let (reply, _) = read_handle();
    let result = reads.begin(1, true, Some(BleReadPolicy::PreserveNotifications), reply);
    assert_eq!(result.unwrap_err().code(), ErrorCode::Unsupported);
    assert!(matches!(
        reads.value(1, Ok(vec![1])),
        Action::Notification(Ok(_))
    ));
    assert!(reads.begin_subscription(1).is_ok());
    let (reply, _) = read_handle();
    assert_eq!(
        reads.begin(1, true, matching(), reply).unwrap_err().code(),
        ErrorCode::Busy
    );
    assert!(matches!(
        reads.subscription(1, true, Ok(())),
        Some(Action::Subscription(Ok(())))
    ));
}

#[test]
fn abandoned_read_holds_slot_until_identifiable_late_value() {
    let mut reads = Reads::default();
    let (reply, old) = read_handle();
    assert!(reads.begin(1, true, matching(), reply).is_ok());
    drop(old);
    let (reply, new) = read_handle();
    assert_eq!(
        reads
            .begin(1, true, matching(), reply.clone())
            .unwrap_err()
            .code(),
        ErrorCode::Busy
    );
    assert!(matches!(
        reads.value(1, Ok(vec![5])),
        Action::Notification(Ok(_))
    ));
    assert_eq!(
        reads
            .begin(1, true, matching(), reply.clone())
            .unwrap_err()
            .code(),
        ErrorCode::Busy
    );
    deliver_read(reads.value(1, Ok(vec![42, 3])));
    assert!(reads.begin(1, true, matching(), reply).is_ok());
    assert_eq!(new.wait(Duration::ZERO).unwrap(), None);
    deliver_read(reads.value(1, Ok(vec![42, 4])));
    assert_eq!(new.wait(Duration::ZERO).unwrap(), Some(vec![42, 4]));
}

#[test]
fn legacy_read_restores_subscription_before_releasing_slot() {
    let mut reads = Reads::default();
    let (reply, read) = read_handle();
    assert!(matches!(
        reads.begin(1, true, None, reply),
        Ok(Action::Notify(false))
    ));
    assert!(matches!(
        reads.subscription(1, false, Ok(())),
        Some(Action::Read)
    ));
    assert!(matches!(reads.value(1, Ok(vec![2])), Action::Notify(true)));
    assert!(matches!(reads.value(1, Ok(vec![3])), Action::Notification(Ok(v)) if v == [3]));
    assert_eq!(read.wait(Duration::ZERO).unwrap(), None);
    deliver_read(reads.subscription(1, true, Ok(())).unwrap());
    assert_eq!(read.wait(Duration::ZERO).unwrap(), Some(vec![2]));
}

fn write(index: usize, response: bool, control: Option<WriteControl>) -> (Write, Arc<Completion>) {
    let completion = Arc::new(Completion::new(control));
    (
        Write {
            index,
            response,
            data: vec![1, 2],
            completion: completion.clone(),
        },
        completion,
    )
}

#[test]
fn stopped_writes_never_submit_from_delegate_queue_or_readiness_wait() {
    let mut writes = Writes::default();
    let deadline = Instant::now() + Duration::from_secs(60);
    let control = WriteControl::new(deadline);
    let (pending, completion) = write(1, false, Some(control.clone()));
    writes.push(pending);
    assert!(writes.next(false).is_none());
    control.cancel();
    assert!(writes.next(true).is_none());
    let error = completion.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Cancelled);
    assert!(!error.delivery_unknown());

    let (_, expired) = write(2, true, Some(WriteControl::new(Instant::now())));
    assert!(!expired.submit());
    let error = expired.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Timeout);
    assert!(!error.delivery_unknown());
}

#[test]
fn submitted_write_cancellation_keeps_acknowledgement_slot_until_drained() {
    let mut writes = Writes::default();
    let control = WriteControl::new(Instant::now() + Duration::from_secs(60));
    let (first, original) = write(1, true, Some(control.clone()));
    writes.push(first);
    let first = writes.next(true).unwrap();
    assert!(first.completion.submit());
    writes.submitted(&first);

    control.cancel();
    let error = original.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Cancelled);
    assert!(error.delivery_unknown());

    let (replacement, next) = write(1, true, None);
    writes.push(replacement);
    assert!(writes.next(true).is_none());
    let (independent, other) = write(2, true, None);
    writes.push(independent);
    let independent = writes.next(false).unwrap();
    assert!(independent.completion.submit());
    writes.submitted(&independent);
    writes.acknowledge(2, Ok(()));
    assert_eq!(other.wait().unwrap(), 2);

    writes.acknowledge(1, Ok(()));
    let replacement = writes.next(true).unwrap();
    assert!(replacement.completion.submit());
    writes.submitted(&replacement);
    writes.acknowledge(1, Err(Error::new(ErrorCode::Io, "replacement failed")));
    assert_eq!(next.wait().unwrap_err().message(), "replacement failed");
}

#[test]
fn disconnect_completes_pending_reads_and_distinguishes_write_submission() {
    let mut reads = Reads::default();
    let (reply, reader) = read_handle();
    assert!(reads.begin(1, true, matching(), reply).is_ok());
    reads.close(&Error::disconnected());
    assert_eq!(
        reader.wait(Duration::ZERO).unwrap_err().code(),
        ErrorCode::Disconnected
    );

    let mut writes = Writes::default();
    let control = || Some(WriteControl::new(Instant::now() + Duration::from_secs(60)));
    let (submitted, submitted_reply) = write(1, true, control());
    assert!(submitted.completion.submit());
    writes.submitted(&submitted);
    let (queued, queued_reply) = write(2, false, control());
    writes.push(queued);
    writes.close(&Error::disconnected());
    let error = submitted_reply.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Disconnected);
    assert!(error.delivery_unknown());
    let error = queued_reply.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Disconnected);
    assert!(!error.delivery_unknown());
}

#[test]
fn acknowledgement_observed_at_deadline_reports_unknown_delivery() {
    let deadline = Instant::now() + Duration::from_secs(60);
    let completion = Completion::new(Some(WriteControl::new(deadline)));
    assert!(completion.submit());
    completion.finish_at(Ok(2), deadline);
    let error = completion.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Timeout);
    assert!(error.delivery_unknown());
}
