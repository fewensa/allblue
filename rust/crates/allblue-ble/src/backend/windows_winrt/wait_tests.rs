use super::*;
use crate::{
    Advertisement, BleBackend, BleChannelDriver, BleConnection, BleEndpoint, BleWriteRequest,
    Characteristic, DiscoveredService, NotificationHandler, ScanSink, Uuid, WritePropertyMode,
};
use allblue_core::{Channel, DiscoveryBackend, WriteControl, WriteMode};
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::thread;
use std::time::Duration;
use windows::{
    core::{implement, Error as WinError, HRESULT},
    Foundation::{AsyncStatus, IAsyncInfo, IAsyncInfo_Impl, IAsyncOperation_Impl},
};

const BUDGET: Duration = Duration::from_millis(250);
const OBSERVATION_LIMIT: Duration = Duration::from_millis(500);
const LIMIT: Duration = Duration::from_secs(3);

#[implement(IAsyncOperation<u32>, IAsyncInfo)]
struct PendingWrite {
    callback: Mutex<Option<AsyncOperationCompletedHandler<u32>>>,
    registered: Sender<()>,
    cancelled: Arc<AtomicUsize>,
}

impl IAsyncOperation_Impl<u32> for PendingWrite_Impl {
    fn SetCompleted(
        &self,
        handler: Option<&AsyncOperationCompletedHandler<u32>>,
    ) -> windows::core::Result<()> {
        *lock(&self.callback) = handler.cloned();
        let _ = self.registered.send(());
        Ok(())
    }

    fn Completed(&self) -> windows::core::Result<AsyncOperationCompletedHandler<u32>> {
        lock(&self.callback)
            .clone()
            .ok_or_else(|| WinError::from_hresult(HRESULT(0x8000ffff_u32 as i32)))
    }

    fn GetResults(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
}

impl IAsyncInfo_Impl for PendingWrite_Impl {
    fn Id(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
    fn Status(&self) -> windows::core::Result<AsyncStatus> {
        Ok(AsyncStatus::Started)
    }
    fn ErrorCode(&self) -> windows::core::Result<HRESULT> {
        Ok(HRESULT(0))
    }
    fn Cancel(&self) -> windows::core::Result<()> {
        self.cancelled.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn Close(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

struct WriteProbe {
    operation: IAsyncOperation<u32>,
    registered: Receiver<()>,
    cancelled: Arc<AtomicUsize>,
}

impl WriteProbe {
    fn new() -> Self {
        let (ready, registered) = mpsc::channel();
        let cancelled = Arc::new(AtomicUsize::new(0));
        let operation = PendingWrite {
            callback: Mutex::new(None),
            registered: ready,
            cancelled: cancelled.clone(),
        }
        .into();
        Self {
            operation,
            registered,
            cancelled,
        }
    }

    fn await_registration(&self) {
        assert!(self.registered.recv_timeout(LIMIT).is_ok());
    }

    fn complete(&self) -> Result<()> {
        self.operation
            .Completed()
            .and_then(|handler| handler.Invoke(&self.operation, AsyncStatus::Completed))
            .map_err(io)
    }

    fn cancellations(&self) -> usize {
        self.cancelled.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
struct TestConnection {
    link: Arc<Link>,
    queued: Mutex<VecDeque<IAsyncOperation<u32>>>,
    notification: Mutex<Option<NotificationHandler>>,
}

impl BleBackend for Arc<TestConnection> {
    fn devices(&self) -> Result<Vec<Advertisement>> {
        Ok(vec![])
    }
    fn start_scan(&self, _: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        panic!("this fixture does not scan")
    }
    fn connect(&self, _: &str, _: Duration) -> Result<Arc<dyn BleConnection>> {
        Ok(self.clone())
    }
}

impl BleConnection for TestConnection {
    fn services(&self) -> Result<Vec<DiscoveredService>> {
        Ok(vec![DiscoveredService {
            uuid: Uuid::assigned(0xff00),
            characteristics: vec![
                Characteristic {
                    uuid: Uuid::assigned(0xff01),
                    properties: 0x10,
                },
                Characteristic {
                    uuid: Uuid::assigned(0xff02),
                    properties: 0x0c,
                },
            ],
        }])
    }
    fn attach(&self, sink: Arc<dyn InboundSink>) -> Result<()> {
        self.link.attach(sink)
    }
    fn subscribe(&self, _: Uuid, _: Uuid, handler: NotificationHandler) -> Result<()> {
        *lock(&self.notification) = Some(handler);
        Ok(())
    }
    fn negotiated_mtu(&self) -> usize {
        23
    }
    fn read_rssi(&self) -> Result<i16> {
        panic!("this fixture does not read RSSI")
    }
    fn is_write_ready(&self) -> bool {
        self.link.open()
    }
    fn write(&self, _: Uuid, _: Uuid, _: WritePropertyMode, _: &[u8]) -> Result<usize> {
        panic!("expected a controlled write")
    }
    fn write_capabilities(&self, property: WritePropertyMode) -> allblue_core::WriteCapabilities {
        crate::write_interrupt::capabilities(property)
    }
    fn write_tracked(
        &self,
        _: Uuid,
        _: Uuid,
        _: WritePropertyMode,
        _: &[u8],
        cutoff: &allblue_core::WriteCancellation,
        submitted: &(dyn Fn() + Sync),
    ) -> Result<usize> {
        self.link
            .write(
                &crate::write_interrupt::Interrupt::Channel(cutoff.clone()),
                || {
                    lock(&self.queued)
                        .pop_front()
                        .ok_or_else(|| WinError::from_hresult(HRESULT(0x8000ffff_u32 as i32)))
                },
                submitted,
            )
            .map(|count| count as usize)
    }
    fn controlled_write_mtu(&self) -> Option<usize> {
        Some(self.negotiated_mtu())
    }
    fn write_with_control(
        &self,
        _: Uuid,
        _: Uuid,
        _: WritePropertyMode,
        bytes: &[u8],
        control: &WriteControl,
    ) -> Result<usize> {
        assert_eq!(bytes.len(), 1);
        self.link
            .write(
                &crate::write_interrupt::Interrupt::Deadline(control.clone()),
                || {
                    lock(&self.queued)
                        .pop_front()
                        .ok_or_else(|| WinError::from_hresult(HRESULT(0x8000ffff_u32 as i32)))
                },
                &|| {},
            )
            .map(|count| count as usize)
    }
    fn close(&self) -> Result<()> {
        self.link.disconnect(DisconnectKind::LocalClose);
        lock(&self.notification).take();
        Ok(())
    }
}

fn channel(probes: &[&WriteProbe]) -> Result<(Channel, Arc<TestConnection>)> {
    let backend = Arc::new(TestConnection {
        queued: Mutex::new(probes.iter().map(|p| p.operation.clone()).collect()),
        ..Default::default()
    });
    let channel = BleChannelDriver::open(&backend, BleEndpoint::new("test device"))?;
    Ok((channel, backend))
}

fn start(channel: &Channel, control: &WriteControl, acknowledged: bool) -> Receiver<Result<()>> {
    let (done, result) = mpsc::channel();
    let channel = channel.clone();
    let control = control.clone();
    thread::spawn(move || {
        let request = BleWriteRequest {
            with_response: Some(acknowledged),
            mode: WriteMode::SinglePacket,
            ..Default::default()
        };
        let _ = done.send(BleChannelDriver::write_characteristic_with_control(
            &channel, b"x", request, &control,
        ));
    });
    result
}

#[test]
fn controlled_write_cancels_only_a_and_same_link_reuses_b_before_late_completion() -> Result<()> {
    let (a, b, c) = (WriteProbe::new(), WriteProbe::new(), WriteProbe::new());
    let (channel, backend) = channel(&[&a, &b, &c])?;
    let started = Instant::now();
    let first = start(&channel, &WriteControl::new(started + BUDGET), true);
    a.await_registration();
    let outcome = first.recv_timeout(OBSERVATION_LIMIT.saturating_sub(started.elapsed()));
    assert!(
        matches!(outcome, Ok(Err(e)) if e.code() == ErrorCode::Timeout && e.delivery_unknown())
    );
    assert_eq!(a.cancellations(), 1);

    let second = start(&channel, &WriteControl::new(Instant::now() + BUDGET), true);
    b.await_registration();
    b.complete()?;
    assert!(matches!(second.recv_timeout(OBSERVATION_LIMIT), Ok(Ok(()))));
    assert_eq!(b.cancellations(), 0);

    thread::sleep(Duration::from_millis(1050).saturating_sub(started.elapsed()));
    let third = start(&channel, &WriteControl::new(Instant::now() + BUDGET), true);
    c.await_registration();
    a.complete()?;
    assert!(matches!(
        third.recv_timeout(Duration::from_millis(25)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    c.complete()?;
    assert!(matches!(third.recv_timeout(OBSERVATION_LIMIT), Ok(Ok(()))));
    assert_eq!(c.cancellations(), 0);

    let handler = lock(&backend.notification)
        .clone()
        .ok_or_else(|| Error::new(ErrorCode::Internal, "Missing subscription"))?;
    handler(b"n");
    let mut received = [0];
    assert_eq!(channel.try_read(&mut received)?, 1);
    assert_eq!(&received, b"n");
    Ok(())
}

#[test]
fn queued_and_submitted_cancellation_do_not_retire_link() -> Result<()> {
    let (a, b) = (WriteProbe::new(), WriteProbe::new());
    let (channel, _) = channel(&[&a, &b])?;
    let active = WriteControl::new(Instant::now() + LIMIT);
    let first = start(&channel, &active, false);
    a.await_registration();

    let queued = WriteControl::new(Instant::now() + BUDGET);
    let expired = start(&channel, &queued, false);
    assert!(matches!(expired.recv_timeout(OBSERVATION_LIMIT),
        Ok(Err(e)) if e.code() == ErrorCode::Timeout && !e.delivery_unknown()));

    let queued = WriteControl::new(Instant::now() + BUDGET);
    let next = start(&channel, &queued, false);
    queued.cancel();
    assert!(matches!(next.recv_timeout(OBSERVATION_LIMIT),
        Ok(Err(e)) if e.code() == ErrorCode::Cancelled && !e.delivery_unknown()));
    assert!(matches!(
        b.registered.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    active.cancel();
    assert!(matches!(first.recv_timeout(OBSERVATION_LIMIT),
        Ok(Err(e)) if e.code() == ErrorCode::Cancelled && e.delivery_unknown()));
    assert_eq!(a.cancellations(), 1);

    let last = start(&channel, &WriteControl::new(Instant::now() + LIMIT), false);
    b.await_registration();
    channel.close()?;
    assert!(matches!(last.recv_timeout(OBSERVATION_LIMIT),
        Ok(Err(e)) if e.code() == ErrorCode::Disconnected && e.delivery_unknown()));
    assert_eq!(b.cancellations(), 1);
    Ok(())
}

#[test]
fn cancel_writes_interrupts_submitted_winrt_operation_and_preserves_next_write() -> Result<()> {
    use allblue_core::WriteOutcome;
    let (a, b) = (WriteProbe::new(), WriteProbe::new());
    let (channel, _) = channel(&[&a, &b])?;
    let (submitted, received) = mpsc::channel();
    let start = || {
        let admitted = channel.prepare_write();
        let submitted = submitted.clone();
        thread::spawn(move || {
            admitted.execute(
                b"x",
                WriteMode::SinglePacket,
                Some(&|| {
                    let _ = submitted.send(());
                }),
            )
        })
    };
    let first = start();
    a.await_registration();
    assert!(received.recv_timeout(LIMIT).is_ok());
    channel.cancel_writes();
    let report = first
        .join()
        .map_err(|_| Error::new(ErrorCode::Internal, "writer panicked"))?;
    assert_eq!(report.outcome, WriteOutcome::Cancelled);
    assert_eq!(report.submitted_unknown_bytes, Some(1));
    assert_eq!(report.unsubmitted_bytes, 0);
    assert_eq!(a.cancellations(), 1);
    let next = start();
    b.await_registration();
    a.complete()?;
    b.complete()?;
    let report = next
        .join()
        .map_err(|_| Error::new(ErrorCode::Internal, "writer panicked"))?;
    assert_eq!(report.outcome, WriteOutcome::Success);
    assert_eq!(report.confirmed_bytes, 1);
    assert_eq!(b.cancellations(), 0);
    Ok(())
}
