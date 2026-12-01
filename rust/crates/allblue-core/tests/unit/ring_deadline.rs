use super::*;
use crate::ErrorCode;
use std::thread;

#[test]
fn ring_spurious_wakeup_preserves_deadline() {
    let ring = RingBuffer::default();
    thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..20 {
                thread::sleep(Duration::from_millis(6));
                ring.data_cv.notify_all();
            }
        });
        let start = Instant::now();
        let result = ring.read(&mut [0], Some(Duration::from_millis(150)));
        let elapsed = start.elapsed();
        assert_eq!(result.map_err(|e| e.code()), Err(ErrorCode::Timeout));
        assert!(
            (Duration::from_millis(150)..=Duration::from_millis(230)).contains(&elapsed),
            "elapsed {elapsed:?}"
        );
    });
}
