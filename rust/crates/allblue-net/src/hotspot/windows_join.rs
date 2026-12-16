use super::WifiRadioInfo;
use allblue_core::Result;

pub(super) type Connection = (String, WifiRadioInfo, i32);

// WlanDisconnect acts on the whole interface. A failed query, a pending
// connection or a replacement profile does not establish ownership.
pub(super) fn selected(
    current: Result<Option<Connection>>,
    target: &str,
    mode: i32,
) -> Result<Option<WifiRadioInfo>> {
    Ok(current?
        .and_then(|(ssid, radio, actual)| (ssid == target && actual == mode).then_some(radio)))
}

pub(super) fn cancel_if_selected(
    current: Result<Option<Connection>>,
    target: &str,
    mode: i32,
    disconnect: impl FnOnce(),
) {
    if let Ok(Some(_)) = selected(current, target, mode) {
        disconnect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use allblue_core::Error;

    #[test]
    fn failed_query_cannot_authorize_disconnect_of_a_replacement() {
        let connection =
            |ssid: &str, mode| Ok(Some((ssid.to_owned(), WifiRadioInfo::default(), mode)));
        for current in [
            Err(Error::timeout()),
            Ok(None),
            connection("Office", 1),
            connection("Printer", 0),
        ] {
            let failed = selected(Err(Error::timeout()), "Printer", 1).inspect_err(|_| {
                cancel_if_selected(current, "Printer", 1, || panic!("disconnected replacement"))
            });
            assert!(failed.is_err());
        }
        let mut disconnected = false;
        cancel_if_selected(connection("Printer", 1), "Printer", 1, || {
            disconnected = true
        });
        assert!(disconnected);
    }
}
