use crate::BleObserver;
use allblue_core::Result;

#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BleAdapterState {
    Unknown,
    On,
    Off,
    Unauthorized,
    Unsupported,
}
pub fn adapter_state() -> Result<BleAdapterState> {
    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        target_os = "android",
        target_vendor = "apple",
        windows
    ))]
    {
        use crate::BleBackend;
        crate::backend::default_backend().adapter_state()
    }
    #[cfg(not(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_env = "ohos",
        target_os = "android",
        target_vendor = "apple",
        windows
    )))]
    {
        Ok(BleAdapterState::Unsupported)
    }
}
pub fn watch_adapter_state() -> Result<BleObserver<BleAdapterState>> {
    #[cfg(target_vendor = "apple")]
    {
        watch_power(crate::backend::apple_cb::subscribe_power)
    }
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    {
        crate::backend::default_backend().watch_adapter_state()
    }
    #[cfg(windows)]
    {
        crate::backend::windows_winrt::watch_adapter_state()
    }
    #[cfg(not(any(
        windows,
        target_vendor = "apple",
        all(target_os = "linux", not(target_env = "ohos"))
    )))]
    {
        BleObserver::new(std::time::Duration::from_millis(500), adapter_state)
    }
}

#[cfg(any(test, target_vendor = "apple"))]
fn watch_power<G: 'static>(
    subscribe: impl FnMut(
            std::sync::Arc<dyn Fn(BleAdapterState) + Send + Sync>,
        ) -> std::result::Result<G, BleAdapterState>
        + Send
        + 'static,
) -> Result<BleObserver<BleAdapterState>> {
    use std::time::Duration;
    BleObserver::from_events(
        Duration::from_millis(500),
        Duration::from_secs(1),
        BleAdapterState::Unknown,
        subscribe,
    )
}

#[cfg(test)]
mod tests {
    use super::{watch_power, BleAdapterState::*};
    use std::{sync::mpsc, time::Duration};

    const LIMIT: Duration = Duration::from_secs(3);

    struct Manager(mpsc::Sender<()>);
    impl Drop for Manager {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }

    #[test]
    fn one_manager_until_cancel() -> Result<(), Box<dyn std::error::Error>> {
        let (opened, managers) = mpsc::channel();
        let (closed, releases) = mpsc::channel();
        let watch = watch_power(move |emit| {
            emit(On);
            let _ = opened.send(emit);
            Ok(Manager(closed.clone()))
        })?;
        let emit = managers.recv_timeout(LIMIT)?;
        assert_eq!(watch.next(LIMIT)?, On);
        emit(On);
        assert!(matches!(
            managers.recv_timeout(Duration::from_millis(1100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        assert!(releases.try_recv().is_err());
        emit(Off);
        emit(Off);
        emit(On);
        assert_eq!(watch.next(LIMIT)?, Off);
        assert_eq!(watch.next(LIMIT)?, On);
        watch.cancel();
        releases.recv_timeout(LIMIT)?;
        emit(On);
        assert!(
            matches!(watch.next(LIMIT), Err(e) if e.code() == allblue_core::ErrorCode::Cancelled)
        );
        Ok(())
    }

    #[test]
    fn passive_then_silent_manager_and_late_power() -> Result<(), Box<dyn std::error::Error>> {
        let (opened, managers) = mpsc::channel();
        let (closed, releases) = mpsc::channel();
        let mut pending = [Unknown, Unauthorized].into_iter();
        let watch = watch_power(move |emit| {
            if let Some(state) = pending.next() {
                return Err(state);
            }
            let _ = opened.send(emit);
            Ok(Manager(closed.clone()))
        })?;
        assert_eq!(watch.next(LIMIT)?, Unknown);
        assert_eq!(watch.next(LIMIT)?, Unauthorized);
        let emit = managers.recv_timeout(LIMIT)?;
        assert_eq!(watch.next(LIMIT)?, Unknown);
        emit(On);
        assert_eq!(watch.next(LIMIT)?, On);
        drop(watch);
        releases.try_recv()?;
        Ok(())
    }

    #[test]
    fn synchronous_duplicate_suppresses_fallback() -> Result<(), Box<dyn std::error::Error>> {
        let (opened, managers) = mpsc::channel();
        let mut pending = true;
        let watch = watch_power(move |emit| {
            if std::mem::take(&mut pending) {
                return Err(Unauthorized);
            }
            emit(Unauthorized);
            let _ = opened.send(emit);
            Ok(())
        })?;
        assert_eq!(watch.next(LIMIT)?, Unauthorized);
        let emit = managers.recv_timeout(LIMIT)?;
        assert!(
            matches!(watch.next(Duration::from_millis(1200)), Err(e) if e.code() == allblue_core::ErrorCode::Timeout)
        );
        emit(On);
        assert_eq!(watch.next(LIMIT)?, On);
        Ok(())
    }

    #[test]
    fn drop_before_first_callback() -> Result<(), Box<dyn std::error::Error>> {
        let (opened, managers) = mpsc::channel();
        let (closed, releases) = mpsc::channel();
        let watch = watch_power(move |_| {
            let _ = opened.send(());
            Ok(Manager(closed.clone()))
        })?;
        managers.recv_timeout(LIMIT)?;
        drop(watch);
        releases.try_recv()?;
        Ok(())
    }
}
