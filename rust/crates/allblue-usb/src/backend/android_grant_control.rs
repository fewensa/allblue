//! The Java grant wait calls back synchronously on the JNI caller's thread.
//! Keep each open control scoped to its call without passing native addresses to Java.
use allblue_core::{ErrorCode, OpenControl, Result};
use std::cell::RefCell;

thread_local! {
    static CURRENT: RefCell<Option<OpenControl>> = const { RefCell::new(None) };
}

pub(super) fn status() -> i32 {
    CURRENT.with_borrow(|slot| match slot {
        Some(control) => control.remaining().map_or_else(|e| e.code() as i32, |_| 0),
        None => ErrorCode::Cancelled as i32,
    })
}

pub(super) fn with_control<T>(control: &OpenControl, run: impl FnOnce() -> Result<T>) -> Result<T> {
    struct Restore(Option<OpenControl>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0.take());
        }
    }
    control.remaining()?;
    let _scope = Restore(CURRENT.replace(Some(control.clone())));
    let result = run();
    control.remaining()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_belongs_to_one_grant_and_is_cleared_on_return() -> Result<()> {
        let first = OpenControl::new(None)?;
        let second = OpenControl::new(None)?;
        let result = with_control(&first, || {
            with_control(&second, || {
                first.cancel();
                assert_eq!(status(), 0);
                assert_eq!(
                    std::thread::spawn(status).join().ok(),
                    Some(ErrorCode::Cancelled as i32)
                );
                Ok(())
            })?;
            assert_eq!(status(), ErrorCode::Cancelled as i32);
            Ok(())
        });
        assert_eq!(result.err().map(|e| e.code()), Some(ErrorCode::Cancelled));
        assert_eq!(status(), ErrorCode::Cancelled as i32);
        with_control(&second, || {
            assert_eq!(status(), 0);
            Ok(())
        })
    }
}
