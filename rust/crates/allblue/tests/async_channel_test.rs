#![cfg(feature = "async")]
mod mock_driver;
use allblue::{AllBlue, ConnectionState, WriteMode};
use futures_lite::{
    future::block_on,
    io::{AsyncReadExt, AsyncWriteExt},
    StreamExt,
};
use mock_driver::{endpoint, flow, MockDriver};
use std::time::Duration;

#[test]
fn async_members_and_streams() -> Result<(), Box<dyn std::error::Error>> {
    block_on(async {
        let ch = AllBlue::open_async(endpoint()).await?;
        assert_eq!(ch.max_packet_size(), 182);
        assert_eq!(ch.state(), ConnectionState::Connected);
        let driver = ch.driver_as::<MockDriver>().ok_or("Missing driver")?;
        let mut packets = ch.watch();
        let mut states = ch.watch_state();
        ch.set_custom_flow(flow())?;
        driver.sink.push_flow_control(&[1]);
        ch.write(b"hello", WriteMode::CustomFlow).await?;
        let mut buf = [0; 5];
        assert_eq!(ch.read(&mut buf[..1], None).await?, 1);
        ch.read_exact(&mut buf[1..], Duration::from_secs(1)).await?;
        assert_eq!(&buf, b"hello");
        ch.clear_read_buffer()?;
        assert_eq!(ch.try_read(&mut buf)?, 0);
        assert_eq!(
            StreamExt::next(&mut packets).await.as_deref(),
            Some(&b"hello"[..])
        );
        ch.close().await?;
        assert_eq!(
            StreamExt::next(&mut states).await,
            Some(ConnectionState::Disconnected)
        );
        Ok(())
    })
}

#[test]
fn async_io_wakes_and_drains_before_eof() -> Result<(), Box<dyn std::error::Error>> {
    block_on(async {
        let sync = AllBlue::open(endpoint())?;
        let mut io = sync.clone().into_async();
        let mut writer = sync.into_async();
        let mut buffer = [0; 7];
        // Arm a read before sending data on a second handle.
        let mut read = Box::pin(AsyncReadExt::read_exact(&mut io, &mut buffer));
        assert!(futures_lite::future::poll_once(&mut read).await.is_none());
        writer.write_all(b"message!").await?;
        writer.flush().await?;
        read.await?;
        assert_eq!(&buffer, b"message");
        AsyncWriteExt::close(&mut writer).await?;
        let mut tail = Vec::new();
        AsyncReadExt::read_to_end(&mut io, &mut tail).await?;
        assert_eq!(tail, b"!");
        Ok(())
    })
}
