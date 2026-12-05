#![allow(clippy::unwrap_used)] // Test fixtures fail immediately on unexpected thread, socket or channel errors.
use allblue_core::{OpenControl, OpenRetry, Result};
use allblue_net::{TcpChannelDriver, TcpEndpoint};
use socket2::{Domain, Socket, Type};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

#[test]
fn transient_connect_failure_retries_after_same_gateway_starts() -> Result<()> {
    let peer = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    peer.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0).into())
        .unwrap();
    let port = peer.local_addr().unwrap().as_socket().unwrap().port();
    let control = OpenControl::new(Some(OpenRetry {
        max_attempts: 2,
        delay: Duration::ZERO,
        timeout: Duration::from_secs(3),
    }))?;
    let mut attempts = 0;
    let (channel, attempts) = control.run(true, move |budget| {
        attempts += 1;
        let mut endpoint = TcpEndpoint::new("127.0.0.1", port);
        let remaining = budget.unwrap();
        // A non-listening socket can time out instead of refusing immediately.
        // Leave part of the shared deadline for the connect after listen().
        endpoint.connect_timeout = if attempts == 1 {
            remaining.min(Duration::from_secs(1))
        } else {
            remaining
        };
        let result = TcpChannelDriver::open(endpoint, Default::default());
        if attempts == 1 {
            assert!(
                matches!(&result, Err(e) if e.is_transient_open()),
                "the connect before listen must fail transiently"
            );
            peer.listen(1).unwrap();
        }
        result.map(|channel| (channel, attempts))
    })?;
    assert_eq!(attempts, 2);
    channel.close()
}
