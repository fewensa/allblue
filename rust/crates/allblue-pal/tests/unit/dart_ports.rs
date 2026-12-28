use super::*;
use std::sync::mpsc;

extern "C" fn reject(_: i64, _: *mut c_void) -> bool {
    false
}

fn spawn(run: Cleanup) -> bool {
    std::thread::Builder::new().spawn(run).is_ok()
}

#[test]
fn failure_before_registration_retires_once() {
    let context = open(123, reject, 0, spawn);
    assert!(!context.is_null());
    assert!(!send(context, 1));
    let (done, received) = mpsc::channel();
    arm(
        context,
        Box::new(move || {
            let _ = done.send(());
        }),
    );
    assert!(received.recv_timeout(Duration::from_secs(3)).is_ok());
    assert!(registry().find(context as usize as i64).is_none());
}

#[test]
fn idle_and_interrupted_registrations_retire_during_churn() {
    let idle = open(123, reject, 0, spawn);
    let interrupted = open(456, reject, 0, spawn);
    let pin = target(interrupted);
    let (done, received) = mpsc::channel();
    arm(
        idle,
        Box::new(move || {
            let _ = done.send(());
        }),
    );
    for port in 1..=60 {
        let context = open(port, reject, 0, spawn);
        arm(context, Box::new(|| {}));
        assert!(!send(context, 1));
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(received.try_recv().is_ok());
    assert!(target(interrupted).is_none());
    assert!(pin.is_some());
    let (done, received) = mpsc::channel();
    arm(
        interrupted,
        Box::new(move || {
            let _ = done.send(());
        }),
    );
    assert!(received.try_recv().is_ok());
}

#[test]
fn failed_post_racing_explicit_close_releases_once() {
    for port in 1..=64 {
        let context = open(port, reject, 0, spawn);
        let (done, received) = mpsc::channel();
        arm(
            context,
            Box::new(move || {
                let _ = done.send(());
            }),
        );
        assert!(!send(context, 42));
        close(context);
        assert!(received.recv_timeout(Duration::from_secs(3)).is_ok());
        assert!(received.try_recv().is_err());
    }
}
