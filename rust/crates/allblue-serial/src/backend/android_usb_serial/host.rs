use crate::SerialEndpoint;
use allblue_core::{ALLBlueDevice, DeviceDetail, Error, ErrorCode, Result, SerialDetail};
use allblue_usb::UsbEndpoint;

const PREFIX: &str = "usb-serial:";

pub fn is_host_endpoint(ep: &SerialEndpoint) -> bool {
    ep.android_fd.is_some() || ep.path.starts_with(PREFIX)
}

// A serial path identifies a single interface and alternate setting on a live
// attachment. Never recover an absent path by searching for the same VID/PID.
fn ports(device: ALLBlueDevice) -> Vec<(ALLBlueDevice, UsbEndpoint)> {
    let DeviceDetail::Usb(info) = device.detail else {
        return Vec::new();
    };
    let vendor_uart = matches!(
        (info.vid, info.pid),
        (0x0403, 0x6001 | 0x6010 | 0x6014 | 0x6015)
            | (0x10c4, 0xea60 | 0xea70 | 0xea71)
            | (0x1a86, 0x7523 | 0x5523)
    );
    let acm = info
        .interfaces
        .iter()
        .any(|i| (i.class_code, i.subclass_code) == (2, 2));
    let mut result = Vec::new();
    for interface in &info.interfaces {
        let eligible =
            (vendor_uart && interface.class_code == 0xff) || (acm && interface.class_code == 0x0a);
        if !eligible || interface.endpoint_count < 2 {
            continue;
        }
        let path = format!(
            "{PREFIX}{}/{}/{}",
            device.id, interface.number, interface.alternate_setting
        );
        let mut serial = crate::discovery::device(SerialDetail {
            path,
            vid: Some(info.vid),
            pid: Some(info.pid),
            serial_number: info.serial_number.clone(),
        });
        serial.name = device.name.clone();
        let mut target = UsbEndpoint::default_for(info.vid, info.pid)
            .with_device_id(device.id.clone())
            .with_alternate_setting(interface.alternate_setting);
        target.interface_number = Some(interface.number);
        result.push((serial, target));
    }
    result.sort_by(|a, b| a.0.id.cmp(&b.0.id));
    result.dedup_by(|a, b| a.0.id == b.0.id);
    result
}

fn selected(ep: &SerialEndpoint, devices: Vec<ALLBlueDevice>) -> Result<UsbEndpoint> {
    devices
        .into_iter()
        .flat_map(ports)
        .find(|(row, target)| {
            row.id == ep.path
                && ep.vid.is_none_or(|v| v == target.vid)
                && ep.pid.is_none_or(|p| p == target.pid)
        })
        .map(|(_, target)| target)
        .ok_or_else(|| {
            Error::new(
                ErrorCode::NotFound,
                "Selected USB serial interface is absent",
            )
        })
}

fn access_with(
    ep: &SerialEndpoint,
    devices: impl FnOnce() -> Result<Vec<ALLBlueDevice>>,
    grant: impl FnOnce(&UsbEndpoint) -> Result<()>,
) -> Result<()> {
    if let Some(fd) = ep.android_fd {
        return if fd >= 0 {
            allblue_usb::backend::android_fd::duplicate_descriptor(fd).map(drop)
        } else {
            Err(Error::new(
                ErrorCode::InvalidArg,
                "Invalid USB serial descriptor",
            ))
        };
    }
    grant(&selected(ep, devices()?)?)
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use allblue_core::{DiscoveryBackend, DiscoverySink};
    use allblue_usb::{
        backend::android_host::{self, AndroidUsbBackend},
        UsbTransportBackend,
    };
    use std::{sync::Arc, time::Duration};

    pub(crate) fn list() -> Result<Vec<ALLBlueDevice>> {
        Ok(AndroidUsbBackend
            .devices()?
            .into_iter()
            .flat_map(ports)
            .map(|p| p.0)
            .collect())
    }

    struct SerialSink(Arc<dyn DiscoverySink>);
    impl DiscoverySink for SerialSink {
        fn push_device(&self, device: ALLBlueDevice) {
            for (row, _) in ports(device) {
                self.0.push_device(row);
            }
        }
        fn report_error(&self, error: Error) {
            self.0.report_error(error);
        }
    }

    pub(crate) fn watch(sink: Arc<dyn DiscoverySink>) -> Result<Box<dyn DiscoveryBackend>> {
        AndroidUsbBackend.start_scan(Arc::new(SerialSink(sink)))
    }

    pub(crate) fn target(ep: &SerialEndpoint) -> Result<UsbEndpoint> {
        selected(ep, AndroidUsbBackend.devices()?)
    }

    /// Check the exact attachment, optionally requesting its Android grant.
    pub fn access(ep: &SerialEndpoint, interactive: bool, timeout: Duration) -> Result<()> {
        access_with(
            ep,
            || AndroidUsbBackend.devices(),
            |usb| android_host::access(usb, interactive, timeout),
        )
    }

    /// Use the caller's deadline and cancellation token while preparing this interface.
    pub fn access_with_control(
        ep: &SerialEndpoint,
        interactive: bool,
        timeout: Duration,
        control: &allblue_core::OpenControl,
    ) -> Result<()> {
        control.remaining()?;
        let result = access_with(
            ep,
            || AndroidUsbBackend.devices(),
            |usb| android_host::access_with_control(usb, interactive, timeout, control),
        );
        control.remaining()?;
        result
    }
}
#[cfg(target_os = "android")]
pub use android::{access, access_with_control};
#[cfg(target_os = "android")]
pub(crate) use android::{list, target, watch};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SerialDeviceExt;
    use allblue_core::{Transport, UsbDetail, UsbInterfaceDescriptor};

    fn device(id: &str, vid: u16, pid: u16, interfaces: &[(u8, u8, u8, u8, u8)]) -> ALLBlueDevice {
        ALLBlueDevice {
            id: id.into(),
            name: Some("Adapter".into()),
            transport: Transport::Usb,
            detail: DeviceDetail::Usb(UsbDetail {
                vid,
                pid,
                serial_number: Some("duplicate".into()),
                interfaces: interfaces
                    .iter()
                    .map(
                        |&(
                            number,
                            alternate_setting,
                            class_code,
                            subclass_code,
                            endpoint_count,
                        )| {
                            UsbInterfaceDescriptor {
                                number,
                                alternate_setting,
                                class_code,
                                subclass_code,
                                protocol_code: 0,
                                endpoint_count,
                            }
                        },
                    )
                    .collect(),
                ..Default::default()
            }),
        }
    }

    #[test]
    fn known_uart_and_acm_interfaces_are_discovered_without_a_grant() {
        for (vid, pid) in [(0x0403, 0x6010), (0x10c4, 0xea60), (0x1a86, 0x7523)] {
            let uart = device(
                "a",
                vid,
                pid,
                &[(1, 0, 0xff, 0, 2), (2, 0, 7, 0, 2), (3, 0, 0xff, 0, 1)],
            );
            let rows = ports(uart);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].0.id, "usb-serial:a/1/0");
        }
        let mut acm = device(
            "c",
            1,
            2,
            &[(0, 0, 2, 2, 1), (1, 0, 10, 0, 0), (1, 1, 10, 0, 2)],
        );
        if let DeviceDetail::Usb(info) = &mut acm.detail {
            info.serial_number = None;
        }
        let rows = ports(acm);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0.id, "usb-serial:c/1/1");
        assert!(ports(device("x", 1, 2, &[(1, 0, 10, 0, 2)])).is_empty());
        assert!(ports(device("x", 0x10c4, 0xffff, &[(0, 0, 0xff, 0, 2)])).is_empty());
    }

    #[test]
    fn grant_and_open_select_the_same_attachment_and_interface(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let a = device("a", 0x0403, 0x6010, &[(0, 0, 255, 0, 2), (1, 1, 255, 0, 2)]);
        let b = device("b", 0x0403, 0x6010, &[(1, 1, 255, 0, 2)]);
        let ep = ports(a.clone())[1].0.to_endpoint()?;
        assert!(is_host_endpoint(&ep));
        for granted in [false, true] {
            let result = access_with(
                &ep,
                || Ok(vec![b.clone(), a.clone()]),
                |target| {
                    assert_eq!(target.device_id.as_deref(), Some("a"));
                    assert_eq!(
                        (target.interface_number, target.alternate_setting),
                        (Some(1), Some(1))
                    );
                    if granted {
                        Ok(())
                    } else {
                        Err(Error::new(ErrorCode::Permission, "Grant denied"))
                    }
                },
            );
            assert_eq!(
                result.err().map(|e| e.code()),
                (!granted).then_some(ErrorCode::Permission)
            );
        }
        let absent = access_with(&ep, || Ok(vec![b.clone()]), |_| panic!("unexpected grant"));
        assert_eq!(absent.err().map(|e| e.code()), Some(ErrorCode::NotFound));
        let mut wrong_pid = ep.clone();
        wrong_pid.pid = Some(0xffff);
        assert_eq!(
            selected(&wrong_pid, vec![a]).err().map(|e| e.code()),
            Some(ErrorCode::NotFound)
        );
        let mut tty = SerialEndpoint::new("/dev/pts/2");
        assert!(!is_host_endpoint(&tty));
        use std::os::fd::AsRawFd;
        let file = std::fs::File::open("/dev/null")?;
        tty.android_fd = Some(file.as_raw_fd());
        assert!(is_host_endpoint(&tty));
        access_with(
            &tty,
            || panic!("unexpected snapshot"),
            |_| panic!("unexpected grant"),
        )?;
        assert!(file.metadata().is_ok());
        tty.android_fd = Some(i32::MAX);
        assert!(access_with(
            &tty,
            || panic!("unexpected snapshot"),
            |_| panic!("unexpected grant"),
        )
        .is_err());
        Ok(())
    }
}
