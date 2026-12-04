use allblue::ble::{adapter_state, BleAdapterState, BleEndpoint, BleProfile};
use allblue::{ALLBlue, Uuid, WriteMode};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(adapter_state()?, BleAdapterState::On);
    let mut endpoint = BleEndpoint::new(std::env::var("ALLBLUE_FIXTURE_BLE_ID")?);
    endpoint.profile = BleProfile::IvtFf00;
    endpoint.override_chunk_size = Some(2);
    let id = Uuid::assigned(0xff04);
    let service = Some(Uuid::assigned(0xff00));
    let timeout = Duration::from_secs(2);

    let channel = ALLBlue::open(endpoint.clone())?;
    let ble = channel.ble().ok_or("missing GATT capability")?;
    assert_eq!(ble.read_characteristic(id, service, timeout)?, [1, 2, 3]);
    assert_eq!(ble.mtu()?.effective_payload, 2);
    channel.write(b"ab", WriteMode::IvtFf03)?;
    channel.close()?;

    futures_lite::future::block_on(async {
        let channel = ALLBlue::open_async(endpoint).await?;
        let ble = channel.ble().ok_or("missing async GATT capability")?;
        assert_eq!(
            ble.read_characteristic(id, service, timeout).await?,
            [1, 2, 3]
        );
        assert_eq!(ble.mtu().await?.effective_payload, 2);
        channel.write(b"cd", WriteMode::IvtFf03).await?;
        channel.close().await?;
        Ok(())
    })
}
