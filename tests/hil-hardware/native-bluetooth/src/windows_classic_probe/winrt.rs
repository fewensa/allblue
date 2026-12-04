use crate::{mark, record, ProbeResult};
use std::{io, sync::mpsc, thread, time::Instant};
use windows::{
    core::{IInspectable, Interface, HSTRING},
    Devices::{
        Bluetooth::BluetoothDevice,
        Enumeration::{
            DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
        },
    },
    Foundation::{
        Collections::{IIterable, IMapView},
        IPropertyValue, TypedEventHandler,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

const ADDRESS: &str = "System.Devices.Aep.DeviceAddress";
const PAIRED: &str = "System.Devices.Aep.IsPaired";

pub(super) fn prepare() -> io::Result<mpsc::Sender<()>> {
    let (ready, configured) = mpsc::sync_channel(0);
    let (control, command) = mpsc::channel();
    thread::Builder::new()
        .name("classic-probe-winrt".into())
        .spawn(move || {
            let watcher = match Watcher::open() {
                Ok(watcher) => watcher,
                Err(error) => {
                    let _ = ready.send(Err(io::Error::other(error.to_string())));
                    return;
                }
            };
            if ready.send(Ok(())).is_err() || command.recv().is_err() {
                return;
            }
            if watcher.start().is_ok() {
                let _ = command.recv();
                watcher.stop();
                // Retain the watcher for asynchronous Stopped and any draining events.
                let _ = command.recv();
            }
        })?;
    configured.recv().map_err(io::Error::other)??;
    Ok(control)
}

struct Apartment;
impl Apartment {
    fn initialize() -> windows::core::Result<Self> {
        // SAFETY: initialize the current thread before using WinRT and balance it on drop.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this guard is dropped on the thread that initialized WinRT.
        unsafe { RoUninitialize() };
    }
}

struct Watcher {
    watcher: DeviceWatcher,
    _apartment: Apartment,
}

impl Watcher {
    fn open() -> ProbeResult<Self> {
        let apartment = Apartment::initialize()?;
        let paired = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
        let unpaired = BluetoothDevice::GetDeviceSelectorFromPairingState(false)?;
        let filter = HSTRING::from(format!("({paired}) OR ({unpaired})"));
        let properties =
            IIterable::<HSTRING>::try_from(vec![HSTRING::from(ADDRESS), HSTRING::from(PAIRED)])?;
        let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
            &filter,
            &properties,
            DeviceInformationKind::AssociationEndpoint,
        )?;
        watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
            |_, info| {
                let at = Instant::now();
                if let Some(info) = info {
                    let id = info.Id().map(|value| value.to_string_lossy());
                    let paired = info.Pairing().and_then(|value| value.IsPaired());
                    let address = info
                        .Properties()
                        .and_then(|properties| property(&properties, ADDRESS))
                        .and_then(|property| property.GetString())
                        .map(|value| value.to_string_lossy());
                    let ready = Instant::now();
                    let callback_work_us = ready.duration_since(at).as_micros();
                    record(
                        ready,
                        format!(
                            "winrt_added_identity_ready address={address:?} paired={paired:?} id={id:?} callback_work_us={callback_work_us}"
                        ),
                    );
                }
                Ok(())
            },
        ))?;
        watcher.Updated(&TypedEventHandler::new(
            |_, info: &Option<DeviceInformationUpdate>| {
                let at = Instant::now();
                if let Some(info) = info {
                    let id = info.Id().map(|value| value.to_string_lossy());
                    let paired = info
                        .Properties()
                        .and_then(|properties| property(&properties, PAIRED))
                        .and_then(|property| property.GetBoolean())
                        .ok();
                    record(
                        at,
                        format!("winrt_updated id={id:?} paired_change={paired:?}"),
                    );
                }
                Ok(())
            },
        ))?;
        watcher.Removed(&TypedEventHandler::new(
            |_, info: &Option<DeviceInformationUpdate>| {
                let at = Instant::now();
                if let Some(info) = info {
                    let id = info.Id().map(|value| value.to_string_lossy());
                    record(at, format!("winrt_removed id={id:?}"));
                }
                Ok(())
            },
        ))?;
        watcher.EnumerationCompleted(&TypedEventHandler::new(|_, _| {
            mark("winrt_enumeration_completed");
            Ok(())
        }))?;
        watcher.Stopped(&TypedEventHandler::new(|_, _| {
            mark("winrt_stopped");
            Ok(())
        }))?;
        Ok(Self {
            watcher,
            _apartment: apartment,
        })
    }

    fn start(&self) -> windows::core::Result<()> {
        mark("winrt_start_enter");
        let result = self.watcher.Start();
        mark(format!("winrt_start_return {result:?}"));
        result
    }

    fn stop(&self) {
        mark("winrt_stop_enter");
        let result = self.watcher.Stop();
        mark(format!("winrt_stop_return {result:?}"));
    }
}

fn property(
    properties: &IMapView<HSTRING, IInspectable>,
    name: &str,
) -> windows::core::Result<IPropertyValue> {
    properties.Lookup(&HSTRING::from(name))?.cast()
}
