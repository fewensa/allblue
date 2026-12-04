use super::*;

#[test]
fn chunked_write_4mb_concurrent_writers() -> Result<()> {
    let (pause, paused) = mpsc::channel();
    let ch = Channel::open_with(
        ChannelConfig {
            write_stall_timeout: Some(LIMIT),
            ..Default::default()
        },
        |sink| {
            let mut d = Driver::new(sink);
            let ready = d.ready.clone();
            let count = AtomicUsize::default();
            d.on_write = Some(Box::new(move |_| {
                if count.fetch_add(1, Ordering::Relaxed) % 512 == 0 {
                    ready.store(false, Ordering::Release);
                    assert!(pause.send(()).is_ok());
                }
            }));
            Ok(Box::new(d))
        },
    )?;
    let sink = driver(&ch).sink.clone();
    let ready = driver(&ch).ready.clone();
    let resume = thread::spawn(move || {
        for () in paused {
            thread::sleep(Duration::from_micros(100));
            ready.store(true, Ordering::Release);
            sink.notify_write_ready();
        }
    });
    let start = Arc::new(Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|tag| {
            let (ch, start) = (ch.clone(), start.clone());
            thread::spawn(move || {
                let payload = vec![tag; 1024 * 1024];
                start.wait();
                ch.write(&payload, WriteMode::Default)
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap_or_else(|_| panic!("Writer panicked"))?;
    }
    let packets = driver(&ch).packets.clone();
    drop(ch);
    resume
        .join()
        .unwrap_or_else(|_| panic!("Resume thread panicked"));
    let packets = packets.lock().unwrap_or_else(PoisonError::into_inner);
    let mut tags = vec![];
    let mut totals = [0; 4];
    for packet in packets.iter() {
        let tag = packet[0];
        assert!(!packet.is_empty() && packet.len() <= 185 && packet.iter().all(|&b| b == tag));
        if tags.last() != Some(&tag) {
            tags.push(tag);
        }
        totals[usize::from(tag)] += packet.len();
    }
    assert_eq!(tags.len(), 4);
    assert_eq!(totals, [1024 * 1024; 4]);
    Ok(())
}

#[test]
fn ivt_ff03_credit_stall_replenish_and_mtu_resize() -> Result<()> {
    let ch = open(ChannelConfig {
        ivt_initial_mtu: Some(20),
        write_stall_timeout: Some(LIMIT),
        ..Default::default()
    })?;
    let writer = ch.clone();
    let (done, rx) = mpsc::channel();
    thread::spawn(move || done.send(writer.write(&[1; 300], WriteMode::IvtFf03)));
    assert!(matches!(
        rx.recv_timeout(Duration::from_millis(20)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    assert!(driver(&ch)
        .packets
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty());
    driver(&ch).sink.push_flow_control(&[2, 100, 0]);
    driver(&ch).sink.push_flow_control(&[1, 3]);
    rx.recv_timeout(LIMIT).unwrap_or_else(|e| panic!("{e}"))?;
    assert_eq!(
        *driver(&ch)
            .packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        vec![vec![1; 100]; 3]
    );
    Ok(())
}

struct Protocol(Option<Box<dyn Fn() + Send + Sync>>);
impl FlowController for Protocol {
    fn parse_flow_packet(&self, bytes: &[u8]) -> FlowDecision {
        if let Some(cb) = &self.0 {
            cb();
        }
        match bytes {
            [0xaa, delta, hi, lo] => FlowDecision {
                credit_delta: i32::from(*delta as i8),
                new_mtu: Some(u16::from_be_bytes([*hi, *lo]) as usize),
            },
            _ => FlowDecision::default(),
        }
    }
}

fn custom(protocol: Protocol) -> CustomFlowConfig {
    CustomFlowConfig {
        initial_credits: 0,
        initial_mtu: None,
        controller: Arc::new(protocol),
    }
}

#[test]
fn custom_flow_protocol_callback_and_hot_swap() -> Result<()> {
    let ch = open(ChannelConfig {
        write_stall_timeout: Some(Duration::ZERO),
        ..Default::default()
    })?;
    let target = ch.clone();
    ch.set_custom_flow(Some(custom(Protocol(Some(Box::new(move || {
        assert_eq!(target.state(), ConnectionState::Connected);
        assert!(target.set_custom_flow(Some(custom(Protocol(None)))).is_ok());
    }))))))?;
    let sink = &driver(&ch).sink;
    sink.push_flow_control(&[0xaa, 7, 0, 3]);
    assert!(
        matches!(ch.write(b"x", WriteMode::CustomFlow), Err(e) if e.code() == ErrorCode::Timeout)
    );
    sink.push_flow_control(&[0xaa, 3, 0, 128]);
    sink.push_flow_control(&[0xaa, 255, 0, 128]);
    ch.write(&[42; 256], WriteMode::CustomFlow)?;
    assert!(
        matches!(ch.write(b"x", WriteMode::CustomFlow), Err(e) if e.code() == ErrorCode::Timeout)
    );
    assert_eq!(
        *driver(&ch)
            .packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        vec![vec![42; 128]; 2]
    );
    Ok(())
}

#[test]
fn default_chunked_preserves_early_frames_for_per_call_modes() -> Result<()> {
    let ch = Channel::open_with(
        ChannelConfig {
            custom_flow: Some(custom(Protocol(None))),
            write_stall_timeout: Some(Duration::ZERO),
            ..Default::default()
        },
        |sink| {
            sink.push_flow_control(&[2, 2, 0]);
            sink.push_flow_control(&[1, 2]);
            sink.push_flow_control(&[0xaa, 2, 0, 3]);
            Ok(Box::new(Driver::new(sink)))
        },
    )?;
    ch.write(b"abcd", WriteMode::IvtFf03)?;
    ch.write(b"123456", WriteMode::CustomFlow)?;
    assert_eq!(
        *driver(&ch)
            .packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        [
            b"ab".to_vec(),
            b"cd".to_vec(),
            b"123".to_vec(),
            b"456".to_vec()
        ]
    );
    Ok(())
}

#[test]
fn single_packet_passthrough_and_oversize_rejection() -> Result<()> {
    let ch = open(ChannelConfig {
        override_chunk_size: Some(1),
        ..Default::default()
    })?;
    ch.write(&[], WriteMode::SinglePacket)?;
    ch.write(b"abc", WriteMode::SinglePacket)?;
    assert!(
        matches!(ch.write(&[0; 186], WriteMode::SinglePacket), Err(e) if e.code() == ErrorCode::PacketTooBig)
    );
    assert_eq!(
        *driver(&ch)
            .packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        [vec![], b"abc".to_vec()]
    );
    Ok(())
}

#[test]
fn credit_stall_preserves_the_exact_prefix_and_fallback_sends_only_the_suffix() -> Result<()> {
    for fallback in [false, true] {
        let config = ChannelConfig {
            ivt_initial_credits: 2,
            ivt_initial_mtu: Some(3),
            write_stall_timeout: Some(Duration::ZERO),
            ..Default::default()
        };
        assert!(!config.ivt_fallback_on_credit_timeout);
        let ch = open(config.with_ivt_fallback_on_credit_timeout(fallback))?;
        let data = b"abc123DEF456";
        let result = ch.write_report(data, WriteMode::IvtFf03);
        let packets = driver(&ch)
            .packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if fallback {
            assert_eq!(result?, data.len());
            assert_eq!(packets.concat(), data);
            assert_eq!(packets.len(), 3);
        } else {
            let err = result.err().unwrap_or_else(|| panic!("Expected an error"));
            assert_eq!(err.code(), ErrorCode::Timeout);
            assert_eq!(err.bytes_written(), 6);
            assert_eq!(packets.concat(), &data[..6]);
        }
    }
    Ok(())
}

#[test]
fn controlled_write_expires_behind_an_existing_writer_and_channel_can_be_reused() -> Result<()> {
    let ch = open(Default::default())?;
    let writer = ch.clone();
    let (active, started) = mpsc::channel();
    let (release, hold) = mpsc::channel();
    let hold = Mutex::new(hold);
    let worker = thread::spawn(move || {
        writer.write_using(b"x", WriteMode::SinglePacket, &|_, _| {
            assert!(active.send(()).is_ok());
            assert!(hold
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .recv_timeout(LIMIT)
                .is_ok());
            Ok(1)
        })
    });
    assert!(started.recv_timeout(LIMIT).is_ok());
    let control = WriteControl::new(Instant::now() + Duration::from_millis(30));
    let result =
        ch.write_using_with_control(b"y", WriteMode::SinglePacket, &control, 20, &|_, _| {
            panic!("expired write must not submit")
        });
    assert!(release.send(()).is_ok());
    worker
        .join()
        .unwrap_or_else(|_| panic!("Writer panicked"))?;
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Timeout && !e.delivery_unknown()));

    let control = WriteControl::new(Instant::now() + LIMIT);
    ch.write_using_with_control(
        b"z",
        WriteMode::SinglePacket,
        &control,
        20,
        &|driver, bytes| driver.write_packet(bytes),
    )?;
    assert_eq!(ch.state(), ConnectionState::Connected);
    Ok(())
}

#[test]
fn controlled_write_expires_waiting_for_flow_credit() -> Result<()> {
    let ch = open(Default::default())?;
    let control = WriteControl::new(Instant::now() + Duration::from_millis(30));
    let result = ch.write_using_with_control(b"x", WriteMode::IvtFf03, &control, 20, &|_, _| {
        panic!("write must wait for credit")
    });
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Timeout && !e.delivery_unknown()));
    assert_eq!(ch.state(), ConnectionState::Connected);
    Ok(())
}

#[test]
fn uncertain_packet_keeps_credit_and_reports_only_confirmed_prefix() -> Result<()> {
    let ch = open(ChannelConfig {
        ivt_initial_credits: 2,
        ivt_initial_mtu: Some(1),
        write_stall_timeout: Some(Duration::ZERO),
        ..Default::default()
    })?;
    let control = WriteControl::new(Instant::now() + LIMIT);
    let result =
        ch.write_using_with_control(b"xy", WriteMode::IvtFf03, &control, 20, &|_, p| match p {
            b"x" => Ok(1),
            _ => Err(Error::cancelled("Write cancelled").with_delivery_unknown()),
        });
    assert!(matches!(result, Err(e) if e.code() == ErrorCode::Cancelled
        && e.bytes_written() == 1 && e.delivery_unknown()));
    assert!(matches!(ch.write(b"z", WriteMode::IvtFf03), Err(e) if e.code() == ErrorCode::Timeout));
    assert_eq!(ch.state(), ConnectionState::Connected);
    Ok(())
}

#[test]
fn report_retains_confirmed_uncertain_and_never_submitted_bytes() -> Result<()> {
    struct FailsSecondPacket {
        submitted: bool,
    }
    impl RawDriver for FailsSecondPacket {
        fn transport(&self) -> Option<Transport> {
            None
        }
        fn max_packet_size(&self) -> usize {
            3
        }
        fn is_write_ready(&self) -> bool {
            true
        }
        fn write_capabilities(&self) -> WriteCapabilities {
            WriteCapabilities {
                observes_submission: self.submitted,
                ..Default::default()
            }
        }
        fn write_packet(&self, _: &[u8]) -> Result<usize> {
            unreachable!()
        }
        fn write_packet_tracked(
            &self,
            packet: &[u8],
            _: &WriteCancellation,
            submitted: &(dyn Fn() + Sync),
        ) -> Result<usize> {
            if self.submitted {
                submitted();
            }
            if packet == b"def" {
                Err(Error::new(ErrorCode::Io, "partial native failure").with_bytes_written(1))
            } else {
                Ok(packet.len())
            }
        }
        fn close(&self) -> Result<()> {
            Ok(())
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }
    for submitted in [false, true] {
        let ch = Channel::open_with(Default::default(), |_| {
            Ok(Box::new(FailsSecondPacket { submitted }))
        })?;
        let whole = AtomicUsize::new(0);
        let cb = || {
            whole.fetch_add(1, Ordering::Relaxed);
        };
        let report = ch.write_report_with(b"abcdefghi", WriteMode::Default, Some(&cb));
        assert_eq!(report.outcome, WriteOutcome::Failure);
        assert_eq!(report.confirmed_bytes, 4);
        assert_eq!(report.submitted_unknown_bytes, submitted.then_some(2));
        assert_eq!(report.unsubmitted_bytes, 3);
        assert_eq!(whole.load(Ordering::Acquire), 0);
        // Here the second packet is the last one: submission can precede failure.
        let report = ch.write_report_with(b"abcdef", WriteMode::Default, Some(&cb));
        assert_eq!(report.outcome, WriteOutcome::Failure);
        assert_eq!(whole.load(Ordering::Acquire), usize::from(submitted));
    }
    Ok(())
}
