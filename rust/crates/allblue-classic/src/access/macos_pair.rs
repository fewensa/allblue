use super::*;
use crate::backend::apple_ea::Control;
use objc2::{define_class, msg_send, rc::Retained, AnyThread, DefinedClass, MainThreadMarker};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use objc2_io_bluetooth::*;
use std::sync::{mpsc, Arc};
use std::time::Instant;

#[path = "macos_panel.rs"]
mod panel;

struct Reporter {
    send: mpsc::Sender<Event>,
    control: Arc<Control>,
}
impl Reporter {
    fn send(&self, event: Event) {
        let _ = self.send.send(event);
        self.control.wake();
    }
}

enum Event {
    Pin,
    Confirm(u32),
    Display(u32),
    Done(i32),
}
define_class!(
    // SAFETY: NSObject has no subclassing requirements; the delegate owns its event sender.
    #[unsafe(super(NSObject))]
    #[name = "ALLBlueClassicPairingDelegate"]
    #[ivars=Reporter]
    struct Delegate;
    // SAFETY: superclass implements NSObjectProtocol.
    unsafe impl NSObjectProtocol for Delegate {}
    impl Delegate {
        #[unsafe(method(devicePairingPINCodeRequest:))]
        fn pin(&self, _: &IOBluetoothDevicePair) { self.ivars().send(Event::Pin); }
        #[unsafe(method(devicePairingUserConfirmationRequest:numericValue:))]
        fn confirm(&self, _: &IOBluetoothDevicePair, value: u32) { self.ivars().send(Event::Confirm(value)); }
        #[unsafe(method(devicePairingUserPasskeyNotification:passkey:))]
        fn display(&self, _: &IOBluetoothDevicePair, value: u32) { self.ivars().send(Event::Display(value)); }
        #[unsafe(method(devicePairingFinished:error:))]
        fn done(&self, _: &IOBluetoothDevicePair, status: i32) { self.ivars().send(Event::Done(status)); }
    }
);

fn result(status: i32) -> Result<AccessStatus> {
    match status {
        0 => Ok(AccessStatus::Ready),
        0x05 | 0x0e | 0x18 | 0x29 => Ok(AccessStatus::Denied),
        0x04 | 0x08 | 0x10 | 0x22 => Ok(AccessStatus::Timeout),
        _ => Err(
            Error::new(ErrorCode::Io, "IOBluetooth device pairing failed").with_os_error(status),
        ),
    }
}

struct Pair(Retained<IOBluetoothDevicePair>, Retained<Delegate>, bool);
impl Drop for Pair {
    fn drop(&mut self) {
        // SAFETY: the pair and its delegate are still owned on the initializing thread.
        unsafe {
            self.0.setDelegate(None);
            if !self.2 {
                self.0.stop();
            }
        }
    }
}

fn controller_powered(controller: &IOBluetoothHostController) -> Result<bool> {
    let selector = objc2::sel!(powerState);
    let class = controller.class();
    // The SDK enum and macOS runtime can disagree on the return signedness.
    // IOBluetooth documents 1 as on for either 32-bit integer encoding.
    if class.verify_sel::<(), u32>(selector).is_ok() {
        // SAFETY: the live controller's selector was verified to return u32 with no arguments.
        let state: u32 = unsafe { msg_send![controller, powerState] };
        Ok(state == 1)
    } else if class.verify_sel::<(), i32>(selector).is_ok() {
        // SAFETY: the live controller's selector was verified to return i32 with no arguments.
        let state: i32 = unsafe { msg_send![controller, powerState] };
        Ok(state == 1)
    } else {
        Err(Error::new(
            ErrorCode::Unsupported,
            "Unsupported Bluetooth controller powerState signature",
        ))
    }
}

pub(super) fn prepare(
    operation: AccessOperation,
    ep: Option<&ClassicEndpoint>,
    interactive: bool,
    remaining: &dyn Fn() -> Result<Duration>,
    handler: Option<&dyn PairingHandler>,
) -> Result<AccessStatus> {
    // SAFETY: framework class methods return retained objects. All objects stay on this thread.
    unsafe {
        if objc2::available!(macos = 10.15) {
            use objc2_core_bluetooth::{CBManager, CBManagerAuthorization as A};
            match CBManager::authorization_class() {
                A::Denied | A::Restricted => return Ok(AccessStatus::Denied),
                A::NotDetermined if !interactive => return Ok(AccessStatus::PermissionNeeded),
                A::NotDetermined => {
                    let bundle = objc2_foundation::NSBundle::mainBundle();
                    if bundle
                        .objectForInfoDictionaryKey(&NSString::from_str(
                            "NSBluetoothAlwaysUsageDescription",
                        ))
                        .is_none()
                    {
                        return Ok(AccessStatus::MissingConfiguration);
                    }
                }
                _ => (),
            }
        }
        let Some(controller) = IOBluetoothHostController::defaultController() else {
            return Ok(AccessStatus::Unavailable);
        };
        if !controller_powered(&controller)? {
            return Ok(AccessStatus::PoweredOff);
        }
        if operation == AccessOperation::Discover {
            return Ok(AccessStatus::Ready);
        }
        let ep = ep.ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Missing Classic endpoint"))?;
        let address = crate::backend::macos_iobt::normalized_address(&ep.device_id)?;
        let device =
            IOBluetoothDevice::deviceWithAddressString(Some(&NSString::from_str(&address)))
                .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown Bluetooth device"))?;
        if device.isPaired() || (operation == AccessOperation::Open && !ep.secure) {
            return Ok(AccessStatus::Ready);
        }
        if !interactive {
            return Ok(AccessStatus::PairingNeeded);
        }
        if MainThreadMarker::new().is_some() {
            return Err(Error::new(
                ErrorCode::Busy,
                "Run the blocking pairing request off the main thread",
            ));
        }
        let Some(handler) = handler else {
            panel::show(crate::config::parse_address(&address)?, remaining()?)?;
            return Ok(if device.isPaired() {
                AccessStatus::Ready
            } else {
                AccessStatus::PairingNeeded
            });
        };
        let (send, events) = mpsc::channel();
        let control = Arc::new(Control::install()?);
        let obj = Delegate::alloc().set_ivars(Reporter {
            send,
            control: control.clone(),
        });
        let delegate: Retained<Delegate> = msg_send![super(obj), init];
        let pair = IOBluetoothDevicePair::pairWithDevice(Some(&device))
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Cannot create device pair"))?;
        let mut pair = Pair(pair, delegate, false);
        pair.0.setDelegate(Some(&pair.1));
        let started = pair.0.start();
        if started != 0 {
            return result(started);
        }
        loop {
            let time = remaining()?;
            if time.is_zero() {
                return Err(Error::timeout());
            }
            let Ok(event) = events.try_recv() else {
                let deadline = Instant::now()
                    .checked_add(time)
                    .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Invalid pairing deadline"))?;
                control.wait(Some(deadline))?;
                continue;
            };
            let digits;
            let challenge = match event {
                Event::Done(code) => {
                    pair.2 = true;
                    return result(code);
                }
                Event::Pin => PairingChallenge::RequestPin,
                Event::Confirm(code) => PairingChallenge::Confirm {
                    passkey: Some(code),
                },
                Event::Display(code) => {
                    digits = format!("{code:06}");
                    PairingChallenge::DisplayPin(&digits)
                }
            };
            let answer = handler.respond(&ep.device_id, challenge)?;
            if remaining()?.is_zero() {
                return Err(Error::timeout());
            }
            match (event, answer) {
                (Event::Pin, PairingResponse::Pin(pin)) if !pin.is_empty() && pin.len() <= 16 => {
                    let mut raw = BluetoothPINCode { data: [0; 16] };
                    raw.data[..pin.len()].copy_from_slice(pin.as_bytes());
                    pair.0.replyPINCode_PINCode(pin.len() as _, &mut raw);
                }
                (Event::Confirm(_), PairingResponse::Accept) => pair.0.replyUserConfirmation(true),
                (Event::Display(_), PairingResponse::Accept) => (),
                _ => return Ok(AccessStatus::Denied),
            }
        }
    }
}
