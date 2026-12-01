use allblue::{
    ble::{BleEndpoint, BleGattProfile},
    ALLBlue, WriteMode,
};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let id = std::env::args().nth(1).ok_or("Pass a BLE device ID")?;
    futures_lite::future::block_on(async {
        let mut endpoint = BleEndpoint::new(id);
        endpoint.profile = BleGattProfile::IvtFf00;
        endpoint.channel.write_stall_timeout = Some(Duration::from_secs(3));
        let ch = ALLBlue::open_async(endpoint).await?;
        let mut packets = ch.watch();
        ch.write(b"STATUS\n", WriteMode::IvtFf03).await?;
        let mut ack = [0; 1];
        ch.read_exact(&mut ack, Duration::from_secs(3)).await?;
        if let Some(packet) = futures_lite::StreamExt::next(&mut packets).await {
            println!("Received {} bytes", packet.len());
        }
        ch.close().await?;
        Ok(())
    })
}
