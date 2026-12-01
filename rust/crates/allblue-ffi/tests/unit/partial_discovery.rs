use super::*;

#[test]
fn unpowered_radio_allows_serial_to_contribute() -> Result<()> {
    let mut visited = Vec::new();
    let mut poll = |transport, _: Hooks| {
        if transport == Transport::Ble {
            return Err(Error::new(
                ErrorCode::Io,
                "Bluetooth adapter is powered off",
            ));
        }
        visited.push(transport);
        Ok(())
    };
    assert!(matches!(visit(Transport::Ble, &mut poll), Err(e) if e.code() == ErrorCode::Io));
    visit(Transport::All, poll)?;
    assert!(visited.contains(&Transport::Serial));
    Ok(())
}
