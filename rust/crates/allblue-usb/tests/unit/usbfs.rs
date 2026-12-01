#![forbid(unsafe_code)]

use super::*;

#[test]
fn kernel_bulk_layout_matches_the_native_pointer_width() {
    use std::mem::{offset_of, size_of};
    let word = size_of::<usize>();
    assert_eq!(size_of::<Urb>(), if word == 8 { 56 } else { 44 });
    assert_eq!(offset_of!(Urb, buffer), if word == 8 { 16 } else { 12 });
    assert_eq!(offset_of!(Urb, context), size_of::<Urb>() - word);
    assert_eq!(size_of::<Control>(), if word == 8 { 24 } else { 16 });
    assert_eq!(size_of::<DisconnectClaim>(), 264);
}

#[test]
fn completed_writes_report_only_transmitted_bytes_and_propagate_device_loss() -> Result<()> {
    let (incoming, rx) = mpsc::channel();
    for (status, actual, expected) in [
        (0, 2, Ok(2)),
        (0, 5, Err(ErrorCode::Io)),
        (-libc::ENODEV, 0, Err(ErrorCode::Disconnected)),
    ] {
        let (reply, written) = mpsc::channel();
        let mut item = Transfer::new(1, vec![0; 4], Some(reply));
        item.urb.status = status;
        item.urb.actual = actual;
        assert_eq!(
            item.complete(&incoming).map_err(|e| e.code()),
            expected.map(|_| ())
        );
        let result = written.recv().map_err(|_| Error::disconnected())?;
        assert_eq!(result.map_err(|e| e.code()), expected);
        assert!(rx.try_recv().is_err());
    }
    Ok(())
}

#[test]
fn pending_payload_precedes_unplug_even_when_recycling_has_stopped() -> Result<()> {
    let (incoming, rx) = mpsc::channel();
    let mut item = Transfer::new(0x81, vec![1, 2, 3], None);
    item.urb.actual = 2;
    item.complete(&incoming)?;
    incoming
        .send(Err(Error::disconnected()))
        .map_err(|_| Error::disconnected())?;
    drop(incoming);
    let mut received = Vec::new();
    let (tx, closed) = mpsc::channel();
    drop(closed);
    let result = deliver(
        rx,
        &AtomicBool::new(false),
        &mut |data| received.extend_from_slice(data),
        |item| {
            assert!(tx.send(item).is_err());
        },
    );
    assert_eq!(received, [1, 2]);
    assert_eq!(
        result.err().map(|e| e.code()),
        Some(ErrorCode::Disconnected)
    );
    Ok(())
}
