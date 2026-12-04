use allblue::{ALLBlue, AccessRequest, AccessStatus, OpenControl, Result};

#[cfg(feature = "net")]
#[test]
fn silent_loopback_and_cancelled_requests() -> Result<()> {
    let target = || allblue::net::TcpEndpoint::new("127.0.0.1", 1);
    let status = ALLBlue::access_status(AccessRequest::open(target()))?;
    assert_eq!(status.status, AccessStatus::Ready);
    assert!(matches!(status.endpoint, Some(allblue::Endpoint::Tcp(_))));
    assert_eq!(
        ALLBlue::request_access(AccessRequest::select(target()))?.status,
        AccessStatus::Unsupported
    );
    let control = OpenControl::new(None)?;
    control.cancel();
    let result = ALLBlue::access_with_control(AccessRequest::open(target()), true, &control)?;
    assert_eq!(result.status, AccessStatus::Cancelled);
    assert!(result.endpoint.is_none());
    Ok(())
}

#[cfg(all(unix, feature = "serial"))]
#[test]
fn removed_exact_serial_target_cannot_be_substituted() -> Result<()> {
    let ep = allblue::serial::SerialEndpoint::new("/allblue-test-missing/serial", 115200);
    let request = AccessRequest::open(ep.clone());
    assert_eq!(
        ALLBlue::access_status(request)?.status,
        AccessStatus::Unavailable
    );
    assert!(ALLBlue::request_access(AccessRequest::open(ep))?
        .endpoint
        .is_none());
    Ok(())
}
