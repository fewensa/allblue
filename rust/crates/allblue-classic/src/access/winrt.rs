use super::*;
use std::sync::mpsc;
use windows::{
    core::{RuntimeType, HSTRING},
    Devices::{
        Bluetooth::{BluetoothAdapter, BluetoothDevice},
        Enumeration::*,
        Radios::RadioState,
    },
    Foundation::{
        AsyncOperationCompletedHandler, Collections::IIterable, Deferral, EventRegistrationToken,
        IAsyncOperation, TypedEventHandler,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

fn os(e: windows::core::Error) -> Error {
    let code = match e.code().0 as u32 {
        0x80070005 => ErrorCode::Permission,
        0x80070490 | 0x8007048f | 0x80004003 => ErrorCode::NotFound,
        0x800704c7 | 0x80004004 => ErrorCode::Cancelled,
        _ => ErrorCode::Io,
    };
    Error::new(code, e.to_string()).with_os_error(e.code().0)
}

struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances successful RoInitialize on the same thread.
            unsafe { RoUninitialize() };
        }
    }
}

fn wait<T: RuntimeType + 'static>(
    op: IAsyncOperation<T>,
    remaining: &dyn Fn() -> Result<Duration>,
) -> Result<T> {
    let (send, receive) = mpsc::channel();
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        let _ = send.send(());
        Ok(())
    }))
    .map_err(os)?;
    if let Err(e) = remaining().and_then(|d| receive.recv_timeout(d).map_err(|_| Error::timeout()))
    {
        let _ = op.Cancel();
        return Err(e);
    }
    op.GetResults().map_err(os)
}

fn find(id: &str, remaining: &dyn Fn() -> Result<Duration>) -> Result<DeviceInformation> {
    let properties = IIterable::<HSTRING>::try_from(Vec::<HSTRING>::new()).map_err(os)?;
    let address = crate::config::parse_address(id)?;
    let address = address.iter().fold(0u64, |v, b| (v << 8) | u64::from(*b));
    let selector = BluetoothDevice::GetDeviceSelectorFromBluetoothAddress(address).map_err(os)?;
    let list = wait(
        DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &selector,
            &properties,
            DeviceInformationKind::AssociationEndpoint,
        )
        .map_err(os)?,
        remaining,
    )?;
    let mut matched = None;
    for i in 0..list.Size().map_err(os)? {
        let info = list.GetAt(i).map_err(os)?;
        if id.starts_with("Bluetooth#")
            && !info
                .Id()
                .map_err(os)?
                .to_string_lossy()
                .eq_ignore_ascii_case(id)
        {
            continue;
        }
        if matched.is_some() {
            return Err(Error::new(
                ErrorCode::Busy,
                "Ambiguous Classic device address",
            ));
        }
        matched = Some(info);
    }
    matched.ok_or_else(|| {
        Error::new(
            ErrorCode::NotFound,
            "Classic association endpoint unavailable",
        )
    })
}

struct Registration(DeviceInformationCustomPairing, EventRegistrationToken);
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.0.RemovePairingRequested(self.1);
    }
}
struct Prompt(DevicePairingRequestedEventArgs, Deferral);
impl Drop for Prompt {
    fn drop(&mut self) {
        let _ = self.1.Complete();
    }
}

impl Prompt {
    fn respond(
        &self,
        id: &str,
        handler: &dyn PairingHandler,
        remaining: &dyn Fn() -> Result<Duration>,
    ) -> Result<()> {
        let kind = self.0.PairingKind().map_err(os)?;
        let pin;
        let challenge = match kind {
            DevicePairingKinds::ProvidePin => PairingChallenge::RequestPin,
            DevicePairingKinds::ConfirmOnly => PairingChallenge::Confirm { passkey: None },
            DevicePairingKinds::ConfirmPinMatch => {
                let digits = self.0.Pin().map_err(os)?.to_string_lossy();
                if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_digit()) {
                    return Err(Error::new(
                        ErrorCode::InvalidArg,
                        "Malformed WinRT confirmation code",
                    ));
                }
                PairingChallenge::Confirm {
                    passkey: digits.parse().ok(),
                }
            }
            DevicePairingKinds::DisplayPin => {
                pin = self.0.Pin().map_err(os)?.to_string_lossy();
                PairingChallenge::DisplayPin(&pin)
            }
            _ => return Ok(()),
        };
        let response = handler.respond(id, challenge)?;
        if remaining()?.is_zero() {
            return Err(Error::timeout());
        }
        match (kind, response) {
            (DevicePairingKinds::ProvidePin, PairingResponse::Pin(pin))
                if !pin.is_empty() && pin.len() <= 16 && !pin.contains('\0') =>
            {
                self.0.AcceptWithPin(&HSTRING::from(pin)).map_err(os)
            }
            (
                DevicePairingKinds::ConfirmPinMatch
                | DevicePairingKinds::DisplayPin
                | DevicePairingKinds::ConfirmOnly,
                PairingResponse::Accept,
            ) => self.0.Accept().map_err(os),
            _ => Ok(()), // completing the deferral without Accept refuses this single prompt
        }
    }
}

fn custom(
    info: &DeviceInformation,
    caller_id: &str,
    handler: &dyn PairingHandler,
    remaining: &dyn Fn() -> Result<Duration>,
) -> Result<DevicePairingResult> {
    let api = info.Pairing().and_then(|p| p.Custom()).map_err(os)?;
    let expected = info.Id().map_err(os)?;
    let (send, events) = mpsc::channel::<Option<Prompt>>();
    let prompts = send.clone();
    let token = api
        .PairingRequested(&TypedEventHandler::<
            DeviceInformationCustomPairing,
            DevicePairingRequestedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                if args.DeviceInformation()?.Id()? == expected {
                    let prompt = Prompt(args.clone(), args.GetDeferral()?);
                    let _ = prompts.send(Some(prompt));
                }
            }
            Ok(())
        }))
        .map_err(os)?;
    let _registration = Registration(api.clone(), token);
    let kinds = DevicePairingKinds::ProvidePin
        | DevicePairingKinds::ConfirmOnly
        | DevicePairingKinds::DisplayPin
        | DevicePairingKinds::ConfirmPinMatch;
    let op = api.PairAsync(kinds).map_err(os)?;
    let result = (|| {
        op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
            let _ = send.send(None);
            Ok(())
        }))
        .map_err(os)?;
        while let Some(prompt) = events
            .recv_timeout(remaining()?)
            .map_err(|_| Error::timeout())?
        {
            prompt.respond(caller_id, handler, remaining)?;
        }
        op.GetResults().map_err(os)
    })();
    if result.is_err() {
        let _ = op.Cancel();
    }
    result
}

fn status(result: DevicePairingResultStatus) -> AccessStatus {
    use DevicePairingResultStatus as R;
    match result {
        R::Paired | R::AlreadyPaired => AccessStatus::Ready,
        R::PairingCanceled => AccessStatus::Cancelled,
        R::AuthenticationTimeout => AccessStatus::Timeout,
        R::ConnectionRejected
        | R::AuthenticationNotAllowed
        | R::AuthenticationFailure
        | R::AccessDenied
        | R::RejectedByHandler => AccessStatus::Denied,
        R::NoSupportedProfiles | R::RequiredHandlerNotRegistered => AccessStatus::Unsupported,
        R::NotReadyToPair | R::HardwareFailure => AccessStatus::Unavailable,
        R::NotPaired => AccessStatus::PairingNeeded,
        _ => AccessStatus::Unknown,
    }
}

pub(super) fn prepare(
    operation: AccessOperation,
    ep: Option<&ClassicEndpoint>,
    interactive: bool,
    remaining: &dyn Fn() -> Result<Duration>,
    handler: Option<&dyn PairingHandler>,
) -> Result<AccessStatus> {
    // SAFETY: the guard balances only our initialization; an existing STA remains caller-owned.
    let _apartment = match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        Ok(()) => Apartment(true),
        Err(e) if e.code().0 as u32 == 0x80010106 => Apartment(false),
        Err(e) => return Err(os(e)),
    };
    let adapter = wait(BluetoothAdapter::GetDefaultAsync().map_err(os)?, remaining)?;
    if !adapter.IsClassicSupported().map_err(os)? {
        return Ok(AccessStatus::Unsupported);
    }
    let radio = wait(adapter.GetRadioAsync().map_err(os)?, remaining)?;
    match radio.State().map_err(os)? {
        RadioState::Off | RadioState::Disabled => return Ok(AccessStatus::PoweredOff),
        RadioState::On => (),
        _ => return Ok(AccessStatus::Unknown),
    }
    if operation == AccessOperation::Discover {
        return Ok(AccessStatus::Ready);
    }
    if operation == AccessOperation::Select {
        return Ok(AccessStatus::Unsupported);
    }
    let ep = ep.ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Missing Classic endpoint"))?;
    if operation == AccessOperation::Open && !ep.secure {
        return Ok(AccessStatus::Ready);
    }
    let info = find(&ep.device_id, remaining)?;
    let pairing = info.Pairing().map_err(os)?;
    if pairing.IsPaired().map_err(os)? {
        return Ok(AccessStatus::Ready);
    }
    if !pairing.CanPair().map_err(os)? {
        return Ok(AccessStatus::Unavailable);
    }
    if !interactive {
        return Ok(AccessStatus::PairingNeeded);
    }
    let result = if let Some(handler) = handler {
        custom(&info, &ep.device_id, handler, remaining)?
    } else {
        wait(pairing.PairAsync().map_err(os)?, remaining)?
    };
    Ok(status(result.Status().map_err(os)?))
}

#[cfg(test)]
#[test]
fn pairing_outcomes_distinguish_refusal_cancellation_and_timeout() {
    use DevicePairingResultStatus as R;
    for (outcome, expected) in [
        (R::AlreadyPaired, AccessStatus::Ready),
        (R::Paired, AccessStatus::Ready),
        (R::AuthenticationTimeout, AccessStatus::Timeout),
        (R::PairingCanceled, AccessStatus::Cancelled),
        (R::RejectedByHandler, AccessStatus::Denied),
        (R::NoSupportedProfiles, AccessStatus::Unsupported),
    ] {
        assert_eq!(status(outcome), expected);
    }
}
