use allblue_core::{ErrorCode, OverflowPolicy, Result, RingBuffer, DEFAULT_RING_CAPACITY};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(2);

#[test]
fn ring_drain_tail_before_disconnect_error() -> Result<()> {
    let ring = RingBuffer::default();
    ring.push(b"OK\r\n")?;
    ring.close();
    ring.close();
    let mut buf = [0; 8];
    assert_eq!(ring.read(&mut buf, None)?, 4);
    assert_eq!(&buf[..4], b"OK\r\n");
    assert_eq!(
        ring.read(&mut buf, None).map_err(|e| e.code()),
        Err(ErrorCode::Disconnected)
    );
    assert_eq!(
        ring.try_read(&mut buf).map_err(|e| e.code()),
        Err(ErrorCode::Disconnected)
    );
    assert_eq!(
        ring.push(b"x").map_err(|e| e.code()),
        Err(ErrorCode::Disconnected)
    );
    Ok(())
}

#[test]
fn closed_exact_read_preserves_short_tail() -> Result<()> {
    let ring = RingBuffer::default();
    ring.push(b"tail")?;
    ring.close();
    assert_eq!(
        ring.read_exact(&mut [0; 5], LIMIT).map_err(|e| e.code()),
        Err(ErrorCode::Disconnected)
    );
    let mut buf = [0; 2];
    ring.read_exact(&mut buf, Duration::ZERO)?;
    assert_eq!(&buf, b"ta");
    assert_eq!(ring.try_read(&mut buf)?, 2);
    assert_eq!(&buf, b"il");
    Ok(())
}

#[test]
fn overflow_retains_the_selected_end_and_counts_loss() -> Result<()> {
    let input: Vec<u8> = (0..2200).map(|i| (i % 251) as u8).collect();
    for policy in [OverflowPolicy::DropOldest, OverflowPolicy::DropNewest] {
        let ring = RingBuffer::new(1, policy);
        ring.push(&input[..900])?;
        assert_eq!(ring.try_read(&mut [0; 700])?, 700);
        ring.push(&input[900..])?;
        let expected = match policy {
            OverflowPolicy::DropNewest => &input[700..1724],
            _ => &input[1176..],
        };
        let mut buf = [0; 1024];
        ring.read_exact(&mut buf, Duration::ZERO)?;
        assert_eq!(buf, expected);
        assert_eq!(ring.dropped_inbound_bytes(), 476);
        assert_eq!(ring.try_read(&mut buf)?, 0);
    }
    Ok(())
}

#[test]
fn default_ring_keeps_latest_64_kib() -> Result<()> {
    for ring in [
        RingBuffer::default(),
        RingBuffer::new(0, OverflowPolicy::default()),
    ] {
        ring.push(b"old")?;
        ring.push(&vec![42; DEFAULT_RING_CAPACITY])?;
        let mut buf = vec![0; DEFAULT_RING_CAPACITY + 1];
        assert_eq!(ring.try_read(&mut buf)?, 65_536);
        assert!(buf[..65_536].iter().all(|&b| b == 42));
        assert_eq!(ring.dropped_inbound_bytes(), 3);
    }
    Ok(())
}

#[test]
fn block_streams_more_than_capacity_through_read_exact() -> Result<()> {
    let ring = Arc::new(RingBuffer::new(1024, OverflowPolicy::Block));
    let writer = Arc::clone(&ring);
    let input: Vec<u8> = (0..4100).map(|i| (i % 251) as u8).collect();
    let bytes = input.clone();
    let producer = thread::spawn(move || writer.push(&bytes));
    let mut buf = vec![0; input.len()];
    ring.read_exact(&mut buf, LIMIT)?;
    assert_eq!(buf, input);
    assert!(matches!(producer.join(), Ok(Ok(()))));
    assert_eq!(ring.dropped_inbound_bytes(), 0);
    Ok(())
}

#[test]
fn clear_and_close_release_blocked_producers() -> Result<()> {
    for close in [false, true] {
        let ring = Arc::new(RingBuffer::new(1024, OverflowPolicy::Block));
        ring.push(&[0; 1024])?;
        let writer = Arc::clone(&ring);
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || tx.send(writer.push(b"next").map_err(|e| e.code())));
        assert_eq!(
            rx.recv_timeout(Duration::from_millis(20)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        if close {
            ring.close();
            assert_eq!(rx.recv_timeout(LIMIT), Ok(Err(ErrorCode::Disconnected)));
        } else {
            ring.clear();
            assert_eq!(rx.recv_timeout(LIMIT), Ok(Ok(())));
            let mut buf = [0; 4];
            assert_eq!(ring.try_read(&mut buf)?, 4);
            assert_eq!(&buf, b"next");
        }
    }
    Ok(())
}

#[test]
fn close_releases_unbounded_reader() {
    let ring = Arc::new(RingBuffer::default());
    let reader = Arc::clone(&ring);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || tx.send(reader.read(&mut [0], None).map_err(|e| e.code())));
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(20)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    ring.close();
    assert_eq!(rx.recv_timeout(LIMIT), Ok(Err(ErrorCode::Disconnected)));
}

#[test]
fn read_exact_trickle_preserves_deadline() {
    let ring = RingBuffer::default();
    thread::scope(|scope| {
        let writer = scope.spawn(|| -> Result<()> {
            for _ in 0..4 {
                thread::sleep(Duration::from_millis(30));
                ring.push(b"x")?;
            }
            Ok(())
        });
        let start = Instant::now();
        let mut buf = [0; 5];
        let result = ring.read_exact(&mut buf, Duration::from_millis(150));
        let elapsed = start.elapsed();
        assert_eq!(result.map_err(|e| e.code()), Err(ErrorCode::Timeout));
        assert!(
            (Duration::from_millis(150)..=Duration::from_millis(230)).contains(&elapsed),
            "elapsed {elapsed:?}"
        );
        assert!(matches!(writer.join(), Ok(Ok(()))));
    });
}
