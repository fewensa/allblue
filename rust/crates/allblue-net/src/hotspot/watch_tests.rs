use super::*;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

const WAIT: Duration = Duration::from_secs(3);

fn info() -> WifiHotspotInfo {
    let local_ip = "192.168.10.2".parse().unwrap();
    WifiHotspotInfo {
        radio: super::super::WifiRadioInfo {
            bssid: Some("12:34:56:78:90:ab".into()),
            ..Default::default()
        },
        ssid: "Printer".into(),
        local_ip,
        prefix_len: 24,
        gateway_ip: None,
        binding: crate::NetworkBinding {
            interface_name: Some("wifi".into()),
            interface_index: Some(5),
            local_ip: Some(local_ip),
            android_network_handle: Some(16),
        },
    }
}

type Sample = (
    Sender<Result<Option<WifiHotspotInfo>>>,
    WifiJoinCancellation,
);
fn fixture() -> (super::super::WifiHotspotSession, Receiver<Sample>) {
    let (observing, reads) = channel();
    let mut session = super::super::WifiHotspotSession::new(info(), || Ok(()));
    session.set_observer(Box::new(move |cancel| {
        let (reply, result) = channel();
        let _ = observing.send((reply, cancel.clone()));
        result
            .recv_timeout(WAIT)
            .unwrap_or_else(|_| Err(Error::timeout()))
    }));
    (session, reads)
}

fn send(reads: &Receiver<Sample>, value: Result<Option<WifiHotspotInfo>>) {
    reads.recv_timeout(WAIT).unwrap().0.send(value).unwrap();
}

#[test]
fn first_state_is_fresh_and_distinct_and_loss_is_terminal() {
    use WifiHotspotState::*;
    let (session, reads) = fixture();
    let first = session.watch_state().unwrap();
    send(&reads, Ok(Some(info())));
    assert_eq!(first.next(WAIT).unwrap(), Some(Connected));

    let second = session.watch_state().unwrap();
    let mut redacted = info();
    redacted.radio.bssid = Some("02:00:00:00:00:00".into());
    send(&reads, Ok(Some(redacted)));
    assert_eq!(second.next(WAIT).unwrap(), Some(Unknown));
    assert_eq!(first.next(WAIT).unwrap(), Some(Unknown));
    send(&reads, Err(Error::timeout()));
    assert_eq!(
        first.next(Duration::from_millis(100)).unwrap_err().code(),
        ErrorCode::Timeout
    );
    send(&reads, Ok(Some(info())));
    assert_eq!(first.next(WAIT).unwrap(), Some(Connected));
    assert_eq!(second.next(WAIT).unwrap(), Some(Connected));

    let mut replaced = info();
    replaced.ssid.clear();
    replaced.binding.android_network_handle = Some(17);
    send(&reads, Ok(Some(replaced)));
    assert_eq!(first.next(WAIT).unwrap(), Some(Lost));
    assert_eq!(second.next(WAIT).unwrap(), Some(Lost));
    assert_eq!(first.next(WAIT).unwrap(), None);
    assert_eq!(
        session.watch_state().unwrap().next(WAIT).unwrap(),
        Some(Lost)
    );
}

#[test]
fn cancellation_and_close_wake_readers_and_ignore_in_flight_loss() {
    use WifiHotspotState::*;
    let (mut session, reads) = fixture();
    let first = Arc::new(session.watch_state().unwrap());
    let (stale, cancel) = reads.recv_timeout(WAIT).unwrap();
    let reader = {
        let first = first.clone();
        thread::spawn(move || first.next(WAIT))
    };
    first.cancel();
    assert!(cancel.is_cancelled());
    assert_eq!(reader.join().unwrap().unwrap(), None);
    let second = session.watch_state().unwrap();
    assert!(reads.try_recv().is_err());
    stale.send(Ok(None)).unwrap();
    send(&reads, Ok(Some(info())));
    assert_eq!(second.next(WAIT).unwrap(), Some(Connected));

    let third = session.watch_state().unwrap();
    let (stale, cancel) = reads.recv_timeout(WAIT).unwrap();
    second.cancel();
    assert!(!cancel.is_cancelled());
    session.close().unwrap();
    assert!(cancel.is_cancelled());
    assert_eq!(third.next(Duration::ZERO).unwrap(), None);
    stale.send(Ok(None)).unwrap();
    assert_eq!(session.watch_state().unwrap().next(WAIT).unwrap(), None);
}

#[test]
fn only_positive_identity_evidence_establishes_replacement() {
    use WifiHotspotState::*;
    let original = info();
    let mut current = original.clone();
    current.ssid = "<unknown ssid>".into();
    current.binding.interface_name = None;
    assert_eq!(classify(&original, &Ok(Some(current.clone()))), Unknown);
    current.ssid = "Other network".into();
    assert_eq!(classify(&original, &Ok(Some(current))), Lost);
    assert_eq!(classify(&original, &Ok(None)), Lost);
}
