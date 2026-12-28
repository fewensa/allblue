use super::*;
use std::sync::mpsc;

extern "C" fn reject(_: i64, _: *mut c_void) -> bool {
    false
}

#[test]
fn failure_before_registration_retires_once() {
    let context = open(123, reject, 0);
    assert!(!context.is_null());
    assert!(!send(context, 1));
    let (done, received) = mpsc::channel();
    arm(context, move || {
        let _ = done.send(());
    });
    assert!(received.recv_timeout(Duration::from_secs(3)).is_ok());
    assert!(!registry().entries.contains_key(&(context as usize)));
}

#[test]
fn failed_post_racing_explicit_close_releases_once() {
    for port in 1..=64 {
        let context = open(port, reject, 0);
        let (done, received) = mpsc::channel();
        arm(context, move || {
            let _ = done.send(());
        });
        assert!(!send(context, 42));
        close(context);
        assert!(received.recv_timeout(Duration::from_secs(3)).is_ok());
        assert!(received.try_recv().is_err());
    }
}
