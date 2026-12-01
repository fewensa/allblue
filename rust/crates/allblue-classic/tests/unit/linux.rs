use super::*;
use std::{sync::mpsc, thread, time::Duration};

#[test]
fn sdp_reads_rfcomm_channel_only_from_the_protocol_list() -> Result<()> {
    // Record 0x0004: L2CAP UUID, followed by RFCOMM UUID + server channel.
    let record = [
        0x35, 19, 0x35, 17, 0x09, 0, 4, 0x35, 12, 0x35, 3, 0x19, 1, 0, 0x35, 5, 0x19, 0, 3, 0x08,
        12,
    ];
    assert_eq!(channel_from_records(&record)?, 12);
    for end in 0..record.len() {
        assert!(channel_from_records(&record[..end]).is_err());
    }
    let mut wrong = record;
    wrong[6] = 5;
    assert!(matches!(channel_from_records(&wrong), Err(e) if e.code() == ErrorCode::NotFound));
    wrong = record;
    wrong[20] = 31;
    assert!(channel_from_records(&wrong).is_err());
    assert!(LinuxBluez::on_channel(0).is_err());
    assert!(LinuxBluez::on_channel(30).is_ok());
    Ok(())
}

#[test]
fn pending_read_wakes_on_pollhup_and_on_close() -> Result<()> {
    for close_local in [true, false] {
        let (socket, peer) = UnixStream::pair().map_err(os)?;
        socket.set_nonblocking(true).map_err(os)?;
        let stream = Arc::new(Stream {
            socket,
            stop: WakePipe::new().map_err(pal)?,
        });
        let (ready, waiting) = mpsc::sync_channel(0);
        let (done, ended) = mpsc::channel();
        let reader = stream.clone();
        let worker = thread::spawn(move || {
            ready.send(()).unwrap_or_default();
            let _ = done.send(reader.read(&mut [0; 1]));
        });
        assert!(waiting.recv().is_ok());
        let start = Instant::now();
        if close_local {
            stream.close()?;
        } else {
            drop(peer);
        }
        let result = ended
            .recv_timeout(Duration::from_millis(20))
            .map_err(|_| Error::timeout())?;
        assert!(start.elapsed() < Duration::from_millis(20));
        if close_local {
            assert!(matches!(result, Err(e) if e.code() == ErrorCode::Disconnected));
        } else {
            assert_eq!(result?, 0);
        }
        assert!(worker.join().is_ok());
    }
    Ok(())
}

#[test]
fn close_wakes_a_backpressured_write() -> Result<()> {
    let (mut socket, _peer) = UnixStream::pair().map_err(os)?;
    socket.set_nonblocking(true).map_err(os)?;
    let bytes = [0; 8192];
    loop {
        match socket.write(&bytes) {
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(e) => return Err(os(e)),
        }
    }
    let stream = Arc::new(Stream {
        socket,
        stop: WakePipe::new().map_err(pal)?,
    });
    let writer = stream.clone();
    let (ready, waiting) = mpsc::sync_channel(0);
    let (done, ended) = mpsc::channel();
    let worker = thread::spawn(move || {
        let _ = ready.send(());
        let _ = done.send(writer.write(&bytes));
    });
    assert!(waiting.recv().is_ok());
    stream.close()?;
    let result = ended
        .recv_timeout(Duration::from_millis(20))
        .map_err(|_| Error::timeout())?;
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Disconnected));
    assert!(worker.join().is_ok());
    Ok(())
}

#[test]
fn sdp_continuation_preserves_uuid_transaction_and_channel() -> Result<()> {
    use std::os::unix::net::UnixDatagram;
    let (client, peer) = UnixDatagram::pair().map_err(os)?;
    client.set_nonblocking(true).map_err(os)?;
    peer.set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(os)?;
    let stream = Stream {
        socket: OwnedFd::from(client).into(),
        stop: WakePipe::new().map_err(pal)?,
    };
    let uuid = Uuid::from_u128(0xbe340001_2345_4000_8000_0123456789ab);
    let server = thread::spawn(move || -> io::Result<()> {
        let fragments: &[&[u8]] = &[
            &[0x35, 14, 0x35, 12, 0x09, 0, 4],
            &[0x35, 7, 0x35, 5, 0x19, 0, 3, 0x08, 7],
        ];
        for (i, &fragment) in fragments.iter().enumerate() {
            let mut request = [0; 64];
            let n = peer.recv(&mut request)?;
            assert_eq!(request[..5], [6, 0, i as u8 + 1, 0, (n - 5) as u8]);
            assert_eq!(request[5..8], [0x35, 17, 0x1c]);
            assert_eq!(&request[8..24], uuid.as_bytes());
            assert_eq!(&request[24..31], &[2, 0, 0x35, 3, 0x09, 0, 4]);
            let (prior, next): (&[u8], &[u8]) = if i == 0 {
                (&[0], &[2, 0xde, 0xad])
            } else {
                (&[2, 0xde, 0xad], &[0])
            };
            assert_eq!(&request[31..n], prior);
            let mut response = vec![
                7,
                0,
                i as u8 + 1,
                0,
                (2 + fragment.len() + next.len()) as u8,
                0,
                fragment.len() as u8,
            ];
            response.extend(fragment);
            response.extend(next);
            peer.send(&response)?;
        }
        Ok(())
    });
    let channel = query_service(&stream, uuid, Instant::now() + Duration::from_secs(2))?;
    assert_eq!(channel, 7);
    assert!(matches!(server.join(), Ok(Ok(()))));
    Ok(())
}

#[test]
fn silent_sdp_peer_consumes_only_the_connection_deadline() -> Result<()> {
    let (socket, _peer) = UnixStream::pair().map_err(os)?;
    socket.set_nonblocking(true).map_err(os)?;
    let stream = Stream {
        socket,
        stop: WakePipe::new().map_err(pal)?,
    };
    let start = Instant::now();
    let timeout = Duration::from_millis(15);
    let result = query_service(&stream, crate::SPP_STANDARD_UUID, start + timeout);
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Timeout));
    assert!((timeout..timeout + Duration::from_millis(50)).contains(&start.elapsed()));
    Ok(())
}
