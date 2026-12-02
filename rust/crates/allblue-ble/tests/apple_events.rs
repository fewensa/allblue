use allblue_ble::{Advertisement, BleDetail, NotificationHandler, ScanSink, Uuid};
use allblue_core::{Error, ErrorCode};
use std::sync::{atomic::Ordering, mpsc, Arc};
use std::time::{Duration, Instant};

#[path = "../src/backend/apple_cb/manufacturer.rs"]
mod manufacturer;
#[path = "../src/backend/apple_cb/native/event.rs"]
mod native;
#[path = "../src/backend/apple_cb/state.rs"]
mod state;

use native::{Event, Peripheral, Service};
use state::{lock, State};

#[test]
fn completions_are_retained_until_consumed_and_scoped_to_the_link(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let a = State::new(None)?;
    let b = State::new(None)?;
    a.event(Event::Ready(false));
    assert!(!a.ready.load(Ordering::Acquire));
    assert!(b.ready.load(Ordering::Acquire));
    a.event(Event::Ready(true));
    assert!(a.ready.load(Ordering::Acquire));

    a.event(Event::Resetting);
    a.event(Event::Power(Ok(())));
    a.wait(None, |p| p.powered.then_some(Ok(())))?;
    a.event(Event::Connected(Ok(())));
    a.wait(None, |p| p.connected.take())?;
    a.event(Event::Services(Ok(vec![Service {
        uuid: "FF00".into(),
        characteristics: vec![(0, "FF02".into(), 4)],
    }])));
    let services = a.wait(None, |p| p.services.take())?;
    assert_eq!(services[0].uuid, "FF00");
    assert_eq!(services[0].characteristics[0].0, 0);
    a.event(Event::Rssi(Ok(-52)));
    assert_eq!(a.wait(None, |p| p.rssi.take())?, -52);
    a.event(Event::Write(Err(Error::new(
        ErrorCode::Io,
        "Write rejected",
    ))));
    assert!(matches!(a.wait(None,|p|p.write.take()),Err(e) if e.code()==ErrorCode::Io));
    assert!(
        matches!(b.wait(Some(Instant::now()),|p|p.write.take()),Err(e) if e.code()==ErrorCode::Timeout)
    );
    Ok(())
}

#[test]
fn disconnect_releases_an_unacknowledged_write(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let state = State::new(None)?;
    let (started, waiting) = mpsc::channel();
    let (done, result) = mpsc::channel();
    let link = state.clone();
    std::thread::spawn(move || {
        let r = link.wait(None, |p| {
            let _ = started.send(());
            p.write.take()
        });
        let _ = done.send(r);
    });
    waiting.recv_timeout(Duration::from_secs(2))?;
    state.event(Event::Disconnected);
    assert!(
        matches!(result.recv_timeout(Duration::from_secs(2)),Ok(Err(e)) if e.code()==ErrorCode::Disconnected)
    );
    Ok(())
}

#[test]
fn early_notification_arrives_before_subscription_confirmation(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let state = State::new(None)?;
    let (tx, rx) = mpsc::channel();
    lock(&state.pending).handlers.insert(
        2,
        Arc::new(move |bytes| {
            let _ = tx.send(bytes.to_vec());
        }),
    );
    state.event(Event::Data(2, Ok(vec![1, 3])));
    state.event(Event::Subscription(Ok(())));
    state.wait(None, |p| p.subscription.take())?;
    assert_eq!(rx.recv_timeout(Duration::from_secs(2))?, [1, 3]);
    Ok(())
}

struct Scan(mpsc::Sender<Advertisement>);
impl ScanSink for Scan {
    fn advertisement(&self, ad: Advertisement) {
        let _ = self.0.send(ad);
    }
    fn report_error(&self, _: Error) {}
}
#[test]
fn scan_callback_preserves_peripheral_identity_and_expands_service_ids(
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let (tx, rx) = mpsc::channel();
    let state = State::new(Some(Arc::new(Scan(tx))))?;
    state.event(Event::Advertisement(Peripheral {
        id: "peripheral".into(),
        name: Some("peripheral name".into()),
        local_name: Some("advertised name".into()),
        tx_power_level: Some(-7),
        service_data: vec![("ff00".into(), vec![8])],
        rssi: -43,
        connectable: true,
        services: vec!["FF00".into()],
        manufacturer: Some(vec![0x34, 0x12, 9]),
    }));
    let ad = rx.recv_timeout(Duration::from_secs(2))?;
    assert_eq!(ad.id, "peripheral");
    assert_eq!(ad.name.as_deref(), Some("peripheral name"));
    assert_eq!(ad.detail.local_name.as_deref(), Some("advertised name"));
    assert_eq!(ad.detail.tx_power_level, Some(-7));
    assert_eq!(ad.detail.service_data, [("ff00".into(), vec![8])]);
    assert_eq!(
        ad.detail.service_uuids,
        [Uuid::assigned(0xff00).to_string()]
    );
    assert_eq!(ad.detail.manufacturer_data, [(0x1234, vec![9])]);
    Ok(())
}

#[path = "../src/backend/apple_cb/native/read.rs"]
mod read;

#[test]
fn subscribed_read_waits_for_pause_and_restores_before_completion() {
    use read::Action::*;
    let mut reads = read::Reads::default();
    assert!(matches!(reads.begin(1, true), Notify(false)));
    assert!(matches!(reads.value(1, Ok(vec![7])), Notification(Ok(v)) if v == [7]));
    assert!(matches!(reads.subscription(1, false, Ok(())), Read));
    assert!(matches!(reads.value(1, Ok(vec![8])), Notify(true)));
    assert!(matches!(reads.value(1, Ok(vec![9])), Notification(Ok(v)) if v == [9]));
    assert!(matches!(reads.subscription(1, true, Ok(())), Complete(Ok(v)) if v == [8]));
    assert!(matches!(
        reads.subscription(2, true, Ok(())),
        Subscription(Ok(()))
    ));
    let state = State::new(None).unwrap_or_else(|e| panic!("{e}"));
    state.event(Event::Read(1, Ok(vec![])));
}
