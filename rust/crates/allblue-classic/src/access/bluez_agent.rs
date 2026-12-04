use super::*;
use dbus::{Message, Path};

fn rejected(call: &Message) -> Message {
    call.error(
        &"org.bluez.Error.Rejected".into(),
        c"Pairing challenge rejected",
    )
}

pub(super) fn reply(
    call: &Message,
    path: &str,
    id: &str,
    handler: &dyn PairingHandler,
    remaining: &dyn Fn() -> Result<Duration>,
) -> Result<Message> {
    let member = call.member();
    let member = member.as_deref().unwrap_or("");
    if matches!(member, "Cancel" | "Release") {
        return Ok(call.method_return());
    }
    if call.get1::<Path>().as_deref() != Some(path) {
        return Ok(rejected(call));
    }
    let displayed;
    let challenge = match member {
        "RequestPinCode" | "RequestPasskey" => PairingChallenge::RequestPin,
        "RequestConfirmation" => {
            let Ok((_, key)) = call.read2::<Path, u32>() else {
                return Ok(rejected(call));
            };
            if key > 999999 {
                return Ok(rejected(call));
            }
            PairingChallenge::Confirm { passkey: Some(key) }
        }
        "RequestAuthorization" => PairingChallenge::Confirm { passkey: None },
        "DisplayPinCode" => {
            let Ok((_, pin)) = call.read2::<Path, String>() else {
                return Ok(rejected(call));
            };
            displayed = pin;
            PairingChallenge::DisplayPin(&displayed)
        }
        "DisplayPasskey" => {
            let Ok((_, key, _)) = call.read3::<Path, u32, u16>() else {
                return Ok(rejected(call));
            };
            displayed = format!("{key:06}");
            PairingChallenge::DisplayPin(&displayed)
        }
        // Pairing grants no additional authorization for individual services.
        _ => return Ok(rejected(call)),
    };
    let response = handler.respond(id, challenge)?;
    if remaining()?.is_zero() {
        return Err(Error::timeout());
    }
    Ok(match (member, response) {
        ("RequestPinCode", PairingResponse::Pin(pin))
            if !pin.is_empty() && pin.len() <= 16 && !pin.contains('\0') =>
        {
            call.method_return().append1(pin)
        }
        ("RequestPasskey", PairingResponse::Pin(pin))
            if !pin.is_empty() && pin.len() <= 6 && pin.bytes().all(|b| b.is_ascii_digit()) =>
        {
            call.method_return().append1(
                pin.parse::<u32>()
                    .map_err(|_| Error::new(ErrorCode::InvalidArg, "Invalid passkey"))?,
            )
        }
        (
            "RequestConfirmation" | "RequestAuthorization" | "DisplayPasskey" | "DisplayPinCode",
            PairingResponse::Accept,
        ) => call.method_return(),
        _ => rejected(call),
    })
}
