use crate::{Error, ErrorCode, Result, WriteMode};

/// Returns the next borrowed packet. Call again on the remaining bytes with
/// fresh limits after each permit, since the driver or peer MTU may change.
pub fn next_chunk(
    remaining: &[u8],
    mode: WriteMode,
    driver_mtu: usize,
    override_chunk_size: Option<usize>,
    peer_mtu: Option<usize>,
) -> Result<&[u8]> {
    if mode == WriteMode::SinglePacket {
        return if remaining.len() <= driver_mtu {
            Ok(remaining)
        } else {
            Err(Error::new(
                ErrorCode::PacketTooBig,
                "Payload exceeds driver MTU",
            ))
        };
    }
    let limit = override_chunk_size
        .into_iter()
        .chain(peer_mtu)
        .fold(driver_mtu, usize::min);
    if limit == 0 && !remaining.is_empty() {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Packet size must be positive",
        ));
    }
    Ok(&remaining[..remaining.len().min(limit)])
}
