#![allow(clippy::unwrap_used)]

use super::{
    native::Event,
    read::{Action, Reads},
    state::{lock, State},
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
        Action::Complete(reply, result) => reply.complete(result),
        action => panic!("expected read completion, got {action:?}"),
    }
}

#[test]
fn matching_read_delivers_n0_n1_n2_in_order_and_returns_only_r() -> allblue_core::Result<()> {
    let limit = Duration::from_secs(2);
    let state = State::new(None)?;
    let (send, notifications) = mpsc::channel();
    lock(&state.pending).handlers.insert(
        1,
        Arc::new(move |bytes| {
            let _ = send.send(bytes.to_vec());
        }),
    );
    let mut reads = Reads::default();
    let notify = |action| match action {
        Action::Notification(data) => state.event(Event::Data(1, data)),
        action => panic!("expected application notification, got {action:?}"),
    };
    notify(reads.value(1, Ok(vec![0])));
    assert_eq!(notifications.recv_timeout(limit).unwrap(), [0]);

    let (reply, handle) = read_handle();
    assert!(matches!(
        reads.begin(1, true, matching(), reply),
        Ok(Action::Read)
    ));
    assert_eq!(handle.wait(Duration::ZERO)?, None);
    notify(reads.value(1, Ok(vec![1])));
    assert_eq!(notifications.recv_timeout(limit).unwrap(), [1]);
    assert!(matches!(
        reads.value(1, Err(Error::new(ErrorCode::Io, "ambiguous callback"))),
        Action::Notification(Err(_))
    ));
    assert_eq!(handle.wait(Duration::ZERO)?, None);

    let response = vec![42, 17];
    deliver_read(reads.value(1, Ok(response.clone())));
    assert_eq!(handle.wait(Duration::ZERO)?, Some(response));
    notify(reads.value(1, Ok(vec![2])));
    assert_eq!(notifications.recv_timeout(limit).unwrap(), [2]);
    assert!(matches!(
        notifications.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    Ok(())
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

#[test]
fn no_response_write_waits_for_capacity_then_reuses_characteristic() {
    let mut writes = Writes::default();
    let control = || WriteControl::new(Instant::now() + Duration::from_secs(60));
    let cancelled = control();
    let (first, original) = write(1, false, Some(cancelled.clone()));
    writes.push(first);
    assert!(writes.next(false).is_none());
    cancelled.cancel();

    let (second, replacement) = write(1, false, Some(control()));
    writes.push(second);
    assert!(writes.next(false).is_none());
    let next = writes.next(true).unwrap();
    assert!(Arc::ptr_eq(&next.completion, &replacement));
    assert!(next.completion.submit());
    next.completion.finish(Ok(next.data.len()));
    let error = original.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Cancelled);
    assert!(!error.delivery_unknown());
    assert_eq!(replacement.wait().unwrap(), 2);
    assert!(writes.next(true).is_none());
}

#[test]
fn same_characteristic_deadline_does_not_submit_b_after_a_drains() {
    let mut writes = Writes::default();
    let control = || WriteControl::new(Instant::now() + Duration::from_secs(3));
    let cancelled = control();
    let (a, first) = write(1, true, Some(cancelled.clone()));
    assert!(a.completion.submit());
    writes.submitted(&a);
    cancelled.cancel();
    assert!(first.wait().unwrap_err().delivery_unknown());

    let (b, second) = write(
        1,
        true,
        Some(WriteControl::new(
            Instant::now() + Duration::from_millis(250),
        )),
    );
    writes.push(b);
    assert!(writes.next(true).is_none());
    let error = second.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Timeout);
    assert!(!error.delivery_unknown());
    writes.acknowledge(1, Ok(()));
    assert!(writes.next(true).is_none());

    let (c, third) = write(1, true, Some(control()));
    writes.push(c);
    let next = writes.next(true).unwrap();
    assert!(next.completion.submit());
    writes.submitted(&next);
    writes.acknowledge(1, Ok(()));
    assert_eq!(third.wait().unwrap(), 2);
}

#[test]
fn failed_native_acknowledgement_keeps_delivery_unknown() {
    let control = WriteControl::new(Instant::now() + Duration::from_secs(3));
    let (write, result) = write(1, true, Some(control));
    assert!(write.completion.submit());
    let mut writes = Writes::default();
    writes.submitted(&write);
    writes.acknowledge(1, Err(Error::new(ErrorCode::Io, "write failure")));
    let error = result.wait().unwrap_err();
    assert_eq!(error.code(), ErrorCode::Io);
    assert!(error.delivery_unknown());
}

#[test]
fn channel_cutoff_observes_native_handoff_before_awaiting_ack() {
    use crate::write_interrupt::{capabilities, Interrupt};
    use allblue_core::{
        Channel, ChannelConfig, RawDriver, Transport, WriteCancellation, WriteMode, WriteOutcome,
    };
    struct Pending(mpsc::Sender<Arc<Completion>>);
    impl RawDriver for Pending {
        fn transport(&self) -> Option<Transport> {
            Some(Transport::Ble)
        }
        fn max_packet_size(&self) -> usize {
            20
        }
        fn is_write_ready(&self) -> bool {
            true
        }
        fn write_packet(&self, _: &[u8]) -> allblue_core::Result<usize> {
            panic!("expected tracked write")
        }
        fn write_capabilities(&self) -> allblue_core::WriteCapabilities {
            capabilities(crate::WritePropertyMode::WithResponse)
        }
        fn write_packet_tracked(
            &self,
            _: &[u8],
            cutoff: &WriteCancellation,
            submitted: &(dyn Fn() + Sync),
        ) -> allblue_core::Result<usize> {
            let completion = Arc::new(Completion::with_interrupt(Some(Interrupt::Channel(
                cutoff.clone(),
            ))));
            self.0.send(completion.clone()).unwrap();
            completion.wait_tracked(submitted)
        }
        fn close(&self) -> allblue_core::Result<()> {
            Ok(())
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }
    let (queue, receiver) = mpsc::channel();
    let ch =
        Channel::open_with(ChannelConfig::default(), |_| Ok(Box::new(Pending(queue)))).unwrap();
    let (submitted, received) = mpsc::channel();
    let start = || {
        let ch = ch.clone();
        let submitted = submitted.clone();
        std::thread::spawn(move || {
            ch.write_report_with(
                b"abc",
                WriteMode::SinglePacket,
                Some(&|| submitted.send(()).unwrap()),
            )
        })
    };
    let operation = start();
    let a = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(a.submit());
    a.handed_off();
    received.recv_timeout(Duration::from_secs(2)).unwrap();
    ch.cancel_writes();
    let report = operation.join().unwrap();
    assert_eq!(report.outcome, WriteOutcome::Cancelled);
    assert_eq!(report.confirmed_bytes, 0);
    assert_eq!(report.submitted_unknown_bytes, Some(3));
    assert_eq!(report.unsubmitted_bytes, 0);

    let operation = start();
    let b = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
    a.finish(Ok(3)); // A late delegate acknowledgement belongs to the old request.
    assert!(b.submit());
    b.handed_off();
    b.finish(Ok(3));
    let report = operation.join().unwrap();
    assert_eq!(report.confirmed_bytes, 3);
    assert_eq!(report.outcome, WriteOutcome::Success);
    assert_eq!(received.try_iter().count(), 1);
}
