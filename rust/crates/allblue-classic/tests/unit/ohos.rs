use super::*;
use allblue_pal::ohos::testing::{idle, install, Response};
use allblue_pal::ohos::ErrorCode as HostCode;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[test]
fn bonded_devices_pair_and_spp_stream() -> Result<()> {
    static READS: AtomicUsize = AtomicUsize::new(0);
    static CLOSED: AtomicUsize = AtomicUsize::new(0);
    let endpoint = ClassicEndpoint::new("peer");
    let uuid = *endpoint.spp_uuid.as_bytes();
    install(move |call| match call.request.operation {
        n if n == Op::ClassicList as u32 => {
            Response::bytes(br#"[{"id":"peer","name":"SPP\u0000padding","paired":true}]"#.to_vec())
        }
        n if n == Op::ClassicPair as u32 && call.text == "peer" => Response::default(),
        n if n == Op::ClassicConnect as u32 && call.request.uuid == uuid => Response::value(11),
        n if n == Op::ClassicRead as u32 => match READS.fetch_add(1, SeqCst) {
            0 => idle(),
            1 => Response::bytes(b"SPP".to_vec()),
            _ => Response::error(HostCode::Disconnected),
        },
        n if n == Op::ClassicWrite as u32 => Response::value(call.bytes.len() as i64),
        n if n == Op::Close as u32 => {
            CLOSED.fetch_add(1, SeqCst);
            Response::default()
        }
        _ => Response::error(HostCode::Unsupported),
    });
    let listed = OhosClassic.devices()?;
    assert_eq!(listed[0].name.as_deref(), Some("SPP"));
    assert!(listed[0].detail.paired);
    pair("peer", COMMAND_TIMEOUT)?;
    let link = OhosClassic.connect(&endpoint)?;
    assert_eq!(link.write(b"hello")?, 5);
    let mut bytes = [0; 3];
    assert_eq!(link.read(&mut bytes)?, 3);
    assert_eq!(&bytes, b"SPP");
    assert_eq!(
        link.read(&mut bytes).err().map(|e| e.code()),
        Some(ErrorCode::Disconnected)
    );
    link.close()?;
    drop(link);
    assert_eq!(CLOSED.load(SeqCst), 1);
    Ok(())
}
