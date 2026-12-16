use super::{Central, Event};
use crate::{BleAdapterState, BleAdapterState::*};
use allblue_core::ErrorCode;
use std::{sync::Arc, time::Duration};

/// Check class authorization without creating a manager or prompting.
pub(crate) fn subscribe(
    emit: Arc<dyn Fn(BleAdapterState) + Send + Sync>,
) -> Result<Central, BleAdapterState> {
    use objc2_core_bluetooth::{CBManager, CBManagerAuthorization};
    if !objc2::available!(macos = 10.15, ios = 13.1, tvos = 13.1, watchos = 6.1) {
        return Err(Unknown);
    }
    // SAFETY: class authorization is available on the checked OS versions.
    match unsafe { CBManager::authorization_class() } {
        CBManagerAuthorization::Denied | CBManagerAuthorization::Restricted => {
            return Err(Unauthorized)
        }
        CBManagerAuthorization::AllowedAlways => {}
        _ => return Err(Unknown),
    }
    Ok(Central::new(Arc::new(move |event| match event {
        Event::Resetting => emit(Unknown),
        Event::Power(power) => emit(match power {
            Ok(()) => On,
            Err(e) => match e.code() {
                ErrorCode::Permission => Unauthorized,
                ErrorCode::Unsupported => Unsupported,
                ErrorCode::Io => Off,
                _ => Unknown,
            },
        }),
        _ => {}
    })))
}

pub(in crate::backend::apple_cb) fn passive_state() -> BleAdapterState {
    let (send, receive) = std::sync::mpsc::channel();
    let _manager = match subscribe(Arc::new(move |value| {
        let _ = send.send(value);
    })) {
        Ok(manager) => manager,
        Err(state) => return state,
    };
    receive
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or(Unknown)
}
