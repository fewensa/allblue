mod mock_driver;
use allblue::{ALLBlue, AllBlue, ChannelConfig, ConnectionState, ErrorCode, WriteMode};
use mock_driver::{endpoint, flow, MockDriver};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    time::Duration,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;
const LIMIT: Duration = Duration::from_secs(2);

#[test]
fn stdio_chunking_and_lines() -> TestResult {
    let ch = AllBlue::open(endpoint())?;
    let driver = ch.driver_as::<MockDriver>().ok_or("Missing driver")?;
    assert!(ch.driver_as::<String>().is_none());
    assert_eq!(ch.max_packet_size(), 182);
    assert_eq!(ch.state(), ConnectionState::Connected);
    let mut io = ch
        .stdio_builder()
        .write_mode(WriteMode::Chunked)
        .read_timeout(Some(Duration::ZERO))
        .build();
    io.write_all(&[7; 1000])?;
    io.flush()?;
    let sizes: Vec<_> = driver
        .packets
        .lock()
        .map_err(|_| "Packet log poisoned")?
        .iter()
        .map(Vec::len)
        .collect();
    assert_eq!(sizes, [182, 182, 182, 182, 182, 90]);
    ch.clear_read_buffer()?;
    assert_eq!(
        io.read(&mut [0])
            .err()
            .ok_or("Expected operation to fail")?
            .kind(),
        io::ErrorKind::TimedOut
    );
    io.write_all(b"one\ntwo\n")?;
    let mut lines = BufReader::new(io);
    let mut line = String::new();
    lines.read_line(&mut line)?;
    assert_eq!(line, "one\n");
    ch.close()?;
    line.clear();
    lines.read_line(&mut line)?;
    assert_eq!(line, "two\n");
    assert_eq!(lines.read_line(&mut line)?, 0);
    assert_eq!(
        ch.stdio()
            .write(b"x")
            .err()
            .ok_or("Expected operation to fail")?
            .kind(),
        io::ErrorKind::BrokenPipe
    );
    Ok(())
}

#[test]
fn watchers_and_pull_reads_receive_independent_copies() -> TestResult {
    let ch = ALLBlue::open(endpoint())?;
    let mut a = ch.watch();
    let mut b = ch.watch();
    let mut state = ch.watch_state();
    ch.write(b"old", WriteMode::SinglePacket)?;
    ch.clear_read_buffer()?;
    assert_eq!(ch.try_read(&mut [0; 1])?, 0);
    ch.write(b"frame", WriteMode::Default)?;
    let mut buffer = [0; 5];
    assert_eq!(ch.read(&mut buffer[..1], Some(LIMIT))?, 1);
    ch.read_exact(&mut buffer[1..], LIMIT)?;
    assert_eq!(&buffer, b"frame");
    for w in [&mut a, &mut b] {
        assert_eq!(w.next().as_deref(), Some(&b"old"[..]));
        assert_eq!(w.next().as_deref(), Some(&b"frame"[..]));
    }
    ch.close()?;
    assert_eq!(state.next(), Some(ConnectionState::Disconnected));
    assert!(a.next().is_none());
    Ok(())
}

#[test]
fn credit_modes_and_configured_limits() -> TestResult {
    let cfg = ChannelConfig {
        write_stall_timeout: Some(Duration::from_millis(30)),
        ivt_initial_mtu: Some(128),
        ..ChannelConfig::default()
    };
    let ch = ALLBlue::open_with_config(endpoint(), cfg)?;
    let driver = ch.driver_as::<MockDriver>().ok_or("Missing driver")?;
    assert_eq!(
        ch.write(&[0; 183], WriteMode::SinglePacket)
            .err()
            .ok_or("Expected operation to fail")?
            .code(),
        ErrorCode::PacketTooBig
    );
    assert_eq!(WriteMode::CustomFlow as i32, 1000);
    for (mode, grant) in [
        (WriteMode::IvtFf03, vec![1, 4]),
        (WriteMode::CustomFlow, vec![4]),
    ] {
        if mode == WriteMode::CustomFlow {
            ch.set_custom_flow(flow())?;
        }
        assert_eq!(
            ch.write(&[0], mode)
                .err()
                .ok_or("Expected operation to fail")?
                .code(),
            ErrorCode::Timeout
        );
        driver.sink.push_flow_control(&grant);
        ch.write(&[0; 512], mode)?;
    }
    let sizes: Vec<_> = driver
        .packets
        .lock()
        .map_err(|_| "Packet log poisoned")?
        .iter()
        .map(Vec::len)
        .collect();
    assert_eq!(sizes, [128; 8]);
    ch.close()?;
    Ok(())
}

#[test]
fn disconnect_releases_read_watch_and_credit_waiters() -> TestResult {
    let ch = ALLBlue::open(endpoint())?;
    let reader = ch.clone();
    let writer = ch.clone();
    let mut watcher = ch.watch();
    let read = std::thread::spawn(move || reader.read_exact(&mut [0], LIMIT));
    let write = std::thread::spawn(move || writer.write(&[0], WriteMode::IvtFf03));
    let watch = std::thread::spawn(move || watcher.next());
    ch.close()?;
    for result in [read, write] {
        assert_eq!(
            result
                .join()
                .map_err(|_| "Waiter panicked")?
                .err()
                .ok_or("Expected operation to fail")?
                .code(),
            ErrorCode::Disconnected
        );
    }
    assert!(watch.join().map_err(|_| "Watcher panicked")?.is_none());
    Ok(())
}
