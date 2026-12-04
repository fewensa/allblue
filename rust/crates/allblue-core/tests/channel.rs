use allblue_core::*;
use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Barrier, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(feature = "async")]
#[path = "channel/async_reads.rs"]
mod async_reads;
#[path = "channel/writes.rs"]
mod writes;

const LIMIT: Duration = Duration::from_secs(2);

type PacketHook = Box<dyn Fn(&[u8]) + Send + Sync>;

struct Driver {
    sink: Arc<dyn InboundSink>,
    ready: Arc<AtomicBool>,
    packets: Arc<Mutex<Vec<Vec<u8>>>>,
    closed: Arc<AtomicUsize>,
    on_write: Option<PacketHook>,
}

impl RawDriver for Driver {
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        185
    }
    fn is_write_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }
    fn write_packet(&self, bytes: &[u8]) -> Result<usize> {
        self.packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(bytes.to_vec());
        if let Some(hook) = &self.on_write {
            hook(bytes);
        }
        Ok(bytes.len())
    }
    fn close(&self) -> Result<()> {
        self.closed.fetch_add(1, Ordering::Relaxed);
        self.sink
            .notify_state_changed(ConnectionState::Disconnected);
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Driver {
    fn new(sink: Arc<dyn InboundSink>) -> Self {
        Self {
            sink,
            ready: Arc::new(AtomicBool::new(true)),
            packets: Default::default(),
            closed: Default::default(),
            on_write: None,
        }
    }
}

fn open(config: ChannelConfig) -> Result<Channel> {
    Channel::open_with(config, |sink| Ok(Box::new(Driver::new(sink))))
}
fn driver(ch: &Channel) -> &Driver {
    ch.driver_as()
        .unwrap_or_else(|| panic!("Missing test driver"))
}

#[test]
fn flow_packets_reach_only_packet_subscribers() -> Result<()> {
    let ch = open(Default::default())?;
    let packets = ch.watch_packets();
    let bytes = ch.watch();
    driver(&ch).sink.push_flow_control(&[1, 2]);
    driver(&ch).sink.push_data(&[3, 4, 5]);
    for (kind, data) in [
        (PacketKind::FlowControl, &[1, 2][..]),
        (PacketKind::Data, &[3, 4, 5][..]),
    ] {
        let packet = packets.try_next()?.ok_or_else(Error::timeout)?;
        assert_eq!(packet.kind, kind);
        assert_eq!(packet.data, data);
    }
    let mut buf = [0; 5];
    assert_eq!(ch.try_read(&mut buf)?, 3);
    assert_eq!(&buf[..3], &[3, 4, 5]);
    assert_eq!(bytes.try_read(&mut buf)?, 3);
    assert_eq!(&buf[..3], &[3, 4, 5]);
    Ok(())
}

#[test]
fn packet_boundaries_and_byte_streams_are_independent() -> Result<()> {
    let ch = open(Default::default())?;
    let packets = ch.watch_packets();
    let bytes = ch.watch();
    let sink = &driver(&ch).sink;
    sink.push_data(&[1, 2]);
    sink.push_data(&[3, 4, 5]);
    for data in [vec![1, 2], vec![3, 4, 5]] {
        assert_eq!(
            packets.try_next()?,
            Some(Packet {
                data,
                ..Default::default()
            })
        );
    }
    let mut buf = [0; 5];
    assert_eq!(bytes.try_read(&mut buf)?, 5);
    assert_eq!(buf, [1, 2, 3, 4, 5]);
    ch.read_exact(&mut buf, LIMIT)?;
    ch.close()?;
    assert_eq!(
        packets.try_next().err().map(|e| e.code()),
        Some(ErrorCode::Disconnected)
    );
    Ok(())
}

#[test]
fn broadcast_tee_watch_and_read_exact_zero_stealing() -> Result<()> {
    let ch = open(Default::default())?;
    let payload: Vec<u8> = (0..4096).map(|i| (i * 13) as u8).collect();
    let mut a = ch.watch();
    let mut b = ch.watch();
    let source = payload.clone();
    let sink = driver(&ch).sink.clone();
    let consumers = [
        thread::spawn(move || a.by_ref().flatten().take(4096).collect::<Vec<_>>()),
        thread::spawn(move || {
            #[cfg(feature = "async")]
            return async_reads::stream_bytes(&mut b, 4096);
            #[cfg(not(feature = "async"))]
            b.by_ref().flatten().take(4096).collect::<Vec<_>>()
        }),
    ];
    let producer = thread::spawn(move || {
        let mut seed = 41_u32;
        let mut rest = &source[..];
        while !rest.is_empty() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = rest.len().min(1 + (seed >> 24) as usize % 88);
            sink.push_data(&rest[..n]);
            rest = &rest[n..];
        }
    });
    let mut read = vec![0; 4096];
    ch.read_exact(&mut read, LIMIT)?;
    producer
        .join()
        .unwrap_or_else(|_| panic!("Producer panicked"));
    ch.close()?;
    assert_eq!(read, payload);
    for consumer in consumers {
        assert_eq!(
            consumer
                .join()
                .unwrap_or_else(|_| panic!("Consumer panicked")),
            payload
        );
    }
    Ok(())
}

#[test]
fn clear_read_buffer_isolates_track_b_from_watch() -> Result<()> {
    let ch = open(Default::default())?;
    let mut watch = ch.watch();
    driver(&ch).sink.push_data(b"STALE");
    ch.clear_read_buffer();
    driver(&ch).sink.push_data(b"FRESH");
    let mut buf = [0; 12];
    assert_eq!(ch.try_read(&mut buf)?, 5);
    assert_eq!(&buf[..5], b"FRESH");
    assert_eq!(watch.next().as_deref(), Some(&b"STALE"[..]));
    assert_eq!(watch.next().as_deref(), Some(&b"FRESH"[..]));
    Ok(())
}

#[test]
fn watcher_and_device_watcher_auto_cleanup_on_drop() -> Result<()> {
    let ch = open(Default::default())?;
    let bells = Arc::new(AtomicUsize::default());
    let signal = bells.clone();
    let watch = ch.open_doorbell_watcher(
        1,
        Some(Box::new(move || {
            signal.fetch_add(1, Ordering::Relaxed);
        })),
    )?;
    let block = [9; 16384];
    for _ in 0..640 {
        driver(&ch).sink.push_data(&block);
    }
    assert_eq!(ch.dropped_inbound_bytes(), 10 * 1024 * 1024 - 65536);
    drop(watch);
    assert_eq!(Arc::strong_count(&bells), 1);
    let hub = WatchHub::default();
    let watch = hub.watch();
    assert_eq!(hub.active_watchers(), 1);
    drop(watch);
    assert_eq!(hub.active_watchers(), 0);

    struct Scan(Arc<AtomicUsize>);
    impl DiscoveryBackend for Scan {
        fn stop(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let stops = Arc::new(AtomicUsize::default());
    drop(DeviceWatcher::open(0, None, |_| {
        Ok(Box::new(Scan(stops.clone())))
    })?);
    assert_eq!(stops.load(Ordering::Relaxed), 1);
    Ok(())
}

#[test]
fn disconnect_wakes_reader_watcher_and_writer_immediately() -> Result<()> {
    for from_driver in [true, false] {
        let ch = open(Default::default())?;
        let (done, rx) = mpsc::channel();
        let mut watch = ch.watch();
        let (bells, rings) = mpsc::channel();
        let bell = bells.clone();
        let _bytes = ch.open_doorbell_watcher(
            1,
            Some(Box::new(move || {
                let _ = bell.send(());
            })),
        )?;
        let mut state = ch.open_state_watcher(
            1,
            Some(Box::new(move || {
                let _ = bells.send(());
            })),
        );
        let start = Arc::new(Barrier::new(5));
        for operation in 0..3 {
            let (c, done, start) = (ch.clone(), done.clone(), start.clone());
            thread::spawn(move || {
                start.wait();
                let result = if operation == 0 {
                    c.read(&mut [0], None).map(|_| ())
                } else {
                    c.write(b"job", WriteMode::IvtFf03)
                };
                assert!(matches!(result, Err(e) if e.code() == ErrorCode::Disconnected));
                done.send(Instant::now())
            });
        }
        let started = start.clone();
        thread::spawn(move || {
            started.wait();
            assert!(watch.next().is_none());
            done.send(Instant::now())
        });
        start.wait();
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(12)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        let before = Instant::now();
        if from_driver {
            driver(&ch)
                .sink
                .notify_state_changed(ConnectionState::Disconnected);
        } else {
            ch.close()?;
        }
        for _ in 0..4 {
            let finished = rx.recv_timeout(LIMIT).unwrap_or_else(|e| panic!("{e}"));
            assert!(finished.duration_since(before) < Duration::from_millis(20));
        }
        assert_eq!(rings.try_iter().count(), 2);
        assert_eq!(state.next(), Some(ConnectionState::Disconnected));
        assert_eq!(state.next(), None);
        ch.close()?;
        assert_eq!(driver(&ch).closed.load(Ordering::Relaxed), 1);
    }
    Ok(())
}

#[test]
fn reentrant_watch_callback_calls_write_unwatch_close() {
    let (done, rx) = mpsc::channel();
    thread::spawn(move || -> Result<()> {
        for _ in 0..1000 {
            let ch = Channel::open_with(Default::default(), |sink| {
                let mut driver = Driver::new(sink.clone());
                driver.on_write = Some(Box::new(move |bytes| {
                    if bytes == b"ask" {
                        sink.push_data(b"reply");
                    }
                }));
                Ok(Box::new(driver))
            })?;
            let id = Arc::new(AtomicU64::default());
            let (target, own_id) = (ch.clone(), id.clone());
            let states = ch.watch_state();
            id.store(
                ch.watch_with_callback(Box::new(move |_| {
                    assert!(target.write(b"ACK", WriteMode::Default).is_ok());
                    assert!(target.unwatch(own_id.load(Ordering::Acquire)).is_ok());
                    assert!(target.close().is_ok());
                }))?,
                Ordering::Release,
            );
            ch.write(b"ask", WriteMode::SinglePacket)?;
            assert_eq!(
                states.into_iter().next(),
                Some(ConnectionState::Disconnected)
            );
            assert_eq!(
                *driver(&ch)
                    .packets
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner),
                [b"ask", b"ACK"]
            );
        }
        let _ = done.send(());
        Ok(())
    });
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(()));
}

#[test]
fn disconnect_during_factory_closes_late_driver_and_sink_is_weak() -> Result<()> {
    let closed = Arc::new(AtomicUsize::default());
    let result = Channel::open_with(Default::default(), |sink| {
        sink.notify_state_changed(ConnectionState::Disconnected);
        let mut d = Driver::new(sink);
        d.closed = closed.clone();
        Ok(Box::new(d))
    });
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Disconnected));
    assert_eq!(closed.load(Ordering::Relaxed), 1);
    let ch = open(Default::default())?;
    let sink = driver(&ch).sink.clone();
    let closed = driver(&ch).closed.clone();
    let mut states = ch.watch_state();
    drop(ch);
    assert_eq!(closed.load(Ordering::Relaxed), 1);
    sink.push_data(b"late");
    assert_eq!(states.next(), Some(ConnectionState::Disconnected));
    Ok(())
}

#[test]
fn lossless_channel_broadcasts_ten_thousand_frames_with_a_stalled_watcher() -> Result<()> {
    let ch = Channel::open_stream_with(
        ChannelConfig {
            overflow_policy: OverflowPolicy::Block,
            ..Default::default()
        },
        |sink| Ok(Box::new(Driver::new(sink))),
    )?;
    let stalled = ch.watch_bytes_with_options(WatcherOptions::broadcast(1));
    let state = ch.watch_state();
    let (progress, received) = mpsc::channel();
    for _ in 0..2 {
        let stream = ch.watch_packets();
        let ack = progress.clone();
        thread::spawn(move || {
            for (expected, packet) in (0..10_000u32).zip(stream) {
                assert_eq!(packet.data, expected.to_le_bytes());
                if (expected + 1) % 100 == 0 {
                    assert!(ack.send(expected).is_ok());
                }
            }
        });
    }
    let sink = driver(&ch).sink.clone();
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        for n in 0..10_000u32 {
            sink.push_data(&n.to_le_bytes());
            if (n + 1) % 100 == 0 {
                for _ in 0..2 {
                    assert_eq!(received.recv_timeout(LIMIT), Ok(n));
                }
            }
        }
        let _ = done.send(());
    });
    let outcome = finished.recv_timeout(Duration::from_secs(5));
    ch.close()?; // Wake the producer even if an overflow regression parked it.
    assert_eq!(outcome, Ok(()));
    assert_eq!(stalled.dropped(), 9999);
    assert_eq!(state.try_next()?, Some(ConnectionState::Disconnected));
    Ok(())
}

#[test]
fn first_disconnect_reason_is_visible_from_terminal_callback() -> Result<()> {
    for local_first in [true, false] {
        let ch = open(Default::default())?;
        let observed = ch.clone();
        let (tx, rx) = mpsc::channel();
        ch.watch_state_with_callback(Box::new(move |state| {
            if state == ConnectionState::Disconnected {
                let _ = tx.send(observed.disconnect_reason());
            }
        }))?;
        assert!(ch.disconnect_reason().is_none());
        let lost = DisconnectReason::new(DisconnectKind::NetworkLost)
            .with_error(Error::new(ErrorCode::Io, "network disappeared").with_os_error(7));
        if local_first {
            ch.close()?;
        }
        driver(&ch).sink.disconnect(lost);
        ch.close()?;
        let reason = rx
            .recv_timeout(LIMIT)
            .ok()
            .flatten()
            .ok_or_else(Error::timeout)?;
        let expected = if local_first {
            DisconnectKind::LocalClose
        } else {
            DisconnectKind::NetworkLost
        };
        assert_eq!(reason.kind, expected);
        assert_eq!(ch.disconnect_reason().map(|r| r.kind), Some(expected));
        assert_eq!(
            reason.error.and_then(|e| e.os_error()),
            if local_first { None } else { Some(7) }
        );
        assert!(rx.try_recv().is_err());
    }
    Ok(())
}

#[test]
fn racing_close_and_loss_publish_one_matching_reason() -> Result<()> {
    for _ in 0..32 {
        let ch = open(Default::default())?;
        let mut states = ch.watch_state();
        let start = Barrier::new(2);
        let sink = driver(&ch).sink.clone();
        thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                sink.disconnect(DisconnectReason::new(DisconnectKind::DeviceRemoved));
            });
            start.wait();
            ch.close()
        })?;
        let first = ch.disconnect_reason().map(|r| r.kind);
        assert!(matches!(
            first,
            Some(DisconnectKind::LocalClose | DisconnectKind::DeviceRemoved)
        ));
        assert_eq!(states.next(), Some(ConnectionState::Disconnected));
        assert_eq!(states.next(), None);
        sink.disconnect(DisconnectReason::new(DisconnectKind::NetworkLost));
        assert_eq!(ch.disconnect_reason().map(|r| r.kind), first);
        assert_eq!(driver(&ch).closed.load(Ordering::Acquire), 1);
    }
    Ok(())
}
