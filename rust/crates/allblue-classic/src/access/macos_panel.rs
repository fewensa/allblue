use super::*;
use dispatch2::DispatchQueue;
use objc2::{class, runtime::AnyObject};
use std::time::Instant;

#[link(name = "IOBluetoothUI", kind = "framework")]
extern "C" {}

pub(super) fn show(address: [u8; 6], timeout: Duration) -> Result<()> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "Invalid pairing deadline"))?;
    let (send, result) = mpsc::channel();
    DispatchQueue::main().exec_async(move || {
        if Instant::now() >= deadline {
            let _ = send.send(Err(Error::timeout()));
            return;
        }
        // SAFETY: system UI runs on the main queue. Both search structures live
        // through runModal and restrict the results to the requested Bluetooth address.
        let status: i32 = unsafe {
            let panel: Retained<AnyObject> =
                msg_send![class!(IOBluetoothPairingController), pairingController];
            let any = u32::from_be_bytes(*b"****");
            let mut device = IOBluetoothDeviceSearchDeviceAttributes {
                address: BluetoothDeviceAddress { data: address },
                name: [0; 248],
                serviceClassMajor: any,
                deviceClassMajor: any,
                deviceClassMinor: any,
            };
            let filter = IOBluetoothDeviceSearchAttributes {
                options: 0,
                maxResults: 1,
                deviceAttributeCount: 1,
                attributeList: &mut device,
            };
            let _: () = msg_send![&*panel, setSearchAttributes: &raw const filter];
            msg_send![&*panel, runModal]
        };
        let outcome = match status {
            -1000 => Ok(()), // NSRunStoppedResponse / kIOBluetoothUISuccess
            -1001 => Err(Error::cancelled("System pairing panel cancelled")),
            _ => {
                Err(Error::new(ErrorCode::Io, "System pairing panel failed").with_os_error(status))
            }
        };
        let _ = send.send(outcome);
    });
    result
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| Error::timeout())?
}
