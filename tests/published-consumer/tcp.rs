use allblue::{net::TcpEndpoint, WriteMode, ALLBlue};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("TCP_PORT")?.parse()?;
    let timeout = Duration::from_secs(5);
    let channel = ALLBlue::open(TcpEndpoint::new("127.0.0.1", port))?;
    channel.write(b"A", WriteMode::Default)?;
    let mut reply = [0];
    channel.read_exact(&mut reply, timeout)?;
    assert_eq!(&reply, b"B");
    channel.close()?;

    futures_lite::future::block_on(async {
        let channel = ALLBlue::open_async(TcpEndpoint::new("127.0.0.1", port)).await?;
        channel.write(b"A", WriteMode::Default).await?;
        let mut reply = [0];
        channel.read_exact(&mut reply, timeout).await?;
        assert_eq!(&reply, b"B");
        channel.close().await
    })?;
    Ok(())
}
