use allblue_core::{AtomicStateCell, ConnectionState, Error, ErrorCode, Transport};

#[test]
fn ffi_discriminants_are_stable() {
    use ErrorCode::*;
    assert_eq!(
        [
            InvalidArg,
            NotFound,
            Permission,
            Timeout,
            Disconnected,
            PacketTooBig,
            Unsupported,
            Busy,
            Io,
            Internal
        ]
        .map(|v| v as i32),
        [-1, -2, -3, -4, -5, -6, -7, -8, -9, -10]
    );
    use ConnectionState as S;
    assert_eq!(
        [
            S::Connecting,
            S::Connected,
            S::Disconnecting,
            S::Disconnected
        ]
        .map(|v| v as u8),
        [0, 1, 2, 3]
    );
    use Transport as T;
    assert_eq!(
        [T::All, T::Ble, T::Classic, T::Usb, T::Serial].map(|v| v as i32),
        [0, 1, 2, 3, 4]
    );
    assert_eq!(T::default(), T::All);
}

#[test]
fn stale_callbacks_cannot_reopen_a_connection() {
    use ConnectionState::*;
    let state = AtomicStateCell::new(Connecting);
    assert!(state.transition(Connected));
    assert!(state.transition(Disconnecting));
    assert!(!state.transition(Connected));
    assert!(state.transition(Disconnected));
    for next in [Connecting, Connected, Disconnecting, Disconnected] {
        assert!(!state.transition(next));
        assert_eq!(state.load(), Disconnected);
    }
}

#[test]
fn transport_errors_preserve_os_diagnostics() {
    let err = Error::new(ErrorCode::Io, "Port unavailable").with_os_error(5);
    assert_eq!(err.code(), ErrorCode::Io);
    assert_eq!(err.message(), "Port unavailable");
    assert_eq!(err.os_error(), Some(5));
    assert_eq!(err.to_string(), "Port unavailable (OS error 5)");
}
