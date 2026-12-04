use super::{Change, Ingress, Input};
use allblue_core::{Error, ErrorCode, Result};
use std::time::Instant;
use windows::{
    core::{IInspectable, Interface, HSTRING},
    Devices::{
        Bluetooth::BluetoothDevice,
        Enumeration::{
            DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
            DeviceWatcherStatus,
        },
    },
    Foundation::{
        Collections::{IIterable, IMapView},
        EventRegistrationToken, IPropertyValue, TypedEventHandler,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

const PAIRED: &str = "System.Devices.Aep.IsPaired";
const NAME: &str = "System.ItemNameDisplay";

pub(super) struct Watcher {
    watcher: DeviceWatcher,
    added: EventRegistrationToken,
    updated: EventRegistrationToken,
    removed: EventRegistrationToken,
    enumerated: EventRegistrationToken,
    stopped: EventRegistrationToken,
    _apartment: Apartment,
}

impl Watcher {
    pub(super) fn start(ingress: Ingress) -> Result<Self> {
        Self::open(ingress).map_err(winrt_error)
    }

    fn open(ingress: Ingress) -> windows::core::Result<Self> {
        let apartment = Apartment::initialize()?;
        let paired = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
        let unpaired = BluetoothDevice::GetDeviceSelectorFromPairingState(false)?;
        let selector = HSTRING::from(format!("({paired}) OR ({unpaired})"));
        let properties =
            IIterable::<HSTRING>::try_from(vec![HSTRING::from(PAIRED), HSTRING::from(NAME)])?;
        let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
            &selector,
            &properties,
            DeviceInformationKind::AssociationEndpoint,
        )?;
        let events = ingress.clone();
        let added = watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
            move |_, info| {
                let at = Instant::now();
                if let Some(info) = info.as_ref().filter(|_| events.active(at)) {
                    let stamp = events.stamp(at);
                    if let Some(id) = identity(info.Id()) {
                        let name = info.Name().ok().map(|name| name.to_string_lossy());
                        let paired = info.Pairing().and_then(|pairing| pairing.IsPaired()).ok();
                        events.send(Input::Device {
                            stamp,
                            id,
                            change: Change::Upsert { name, paired },
                        });
                    }
                }
                Ok(())
            },
        ))?;
        let events = ingress.clone();
        let updated = watcher.Updated(&TypedEventHandler::<
            DeviceWatcher,
            DeviceInformationUpdate,
        >::new(move |_, info| {
            let at = Instant::now();
            if let Some(info) = info.as_ref().filter(|_| events.active(at)) {
                let stamp = events.stamp(at);
                if let Some(id) = identity(info.Id()) {
                    let properties = info.Properties().ok();
                    let name = properties
                        .as_ref()
                        .and_then(|properties| property(properties, NAME)?.GetString().ok())
                        .map(|name| name.to_string_lossy());
                    let paired = properties
                        .as_ref()
                        .and_then(|properties| property(properties, PAIRED)?.GetBoolean().ok());
                    events.send(Input::Device {
                        stamp,
                        id,
                        change: Change::Upsert { name, paired },
                    });
                }
            }
            Ok(())
        }))?;
        let events = ingress.clone();
        let removed = watcher.Removed(&TypedEventHandler::<
            DeviceWatcher,
            DeviceInformationUpdate,
        >::new(move |_, info| {
            let at = Instant::now();
            if let Some(info) = info.as_ref().filter(|_| events.active(at)) {
                let stamp = events.stamp(at);
                if let Some(id) = identity(info.Id()) {
                    events.send(Input::Device {
                        stamp,
                        id,
                        change: Change::Removed,
                    });
                }
            }
            Ok(())
        }))?;
        let events = ingress.clone();
        let enumerated = watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
            events.enumeration_completed(Instant::now());
            Ok(())
        }))?;
        let events = ingress.clone();
        let stopped = watcher.Stopped(&TypedEventHandler::<DeviceWatcher, IInspectable>::new(
            move |watcher, _| {
                let result = if watcher.as_ref().and_then(|w| w.Status().ok())
                    == Some(DeviceWatcherStatus::Aborted)
                {
                    Err(Error::new(
                        ErrorCode::Io,
                        "Windows aborted Classic discovery",
                    ))
                } else {
                    Ok(())
                };
                events.send(Input::End(result));
                Ok(())
            },
        ))?;
        let provider = Self {
            watcher,
            added,
            updated,
            removed,
            enumerated,
            stopped,
            _apartment: apartment,
        };
        if ingress.active(Instant::now()) {
            provider.watcher.Start()?;
        }
        Ok(provider)
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.watcher.RemoveAdded(self.added);
        let _ = self.watcher.RemoveUpdated(self.updated);
        let _ = self.watcher.RemoveRemoved(self.removed);
        let _ = self.watcher.RemoveEnumerationCompleted(self.enumerated);
        let _ = self.watcher.RemoveStopped(self.stopped);
        if matches!(
            self.watcher.Status(),
            Ok(DeviceWatcherStatus::Started | DeviceWatcherStatus::EnumerationCompleted)
        ) {
            let _ = self.watcher.Stop();
        }
    }
}

fn identity(value: windows::core::Result<HSTRING>) -> Option<String> {
    let id = String::from_utf16(value.ok()?.as_wide()).ok()?;
    (!id.is_empty()).then_some(id)
}

fn property(properties: &IMapView<HSTRING, IInspectable>, name: &str) -> Option<IPropertyValue> {
    properties.Lookup(&HSTRING::from(name)).ok()?.cast().ok()
}

fn winrt_error(error: windows::core::Error) -> Error {
    let code = error.code().0;
    let kind = if code == 0x8007_0005u32 as i32 {
        ErrorCode::Permission
    } else {
        ErrorCode::Io
    };
    Error::new(kind, error.to_string()).with_os_error(code)
}

struct Apartment;
impl Apartment {
    fn initialize() -> windows::core::Result<Self> {
        // SAFETY: this new worker uses WinRT only while the matching guard is alive.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: the provider and guard stay on the worker that initialized WinRT.
        unsafe { RoUninitialize() };
    }
}

#[cfg(test)]
#[test]
fn creates_the_native_classic_aep_watcher_without_radio_access() -> windows::core::Result<()> {
    use crate::backend::windows_discovery::{DeliveryGate, IngressState};
    use std::{
        sync::{atomic::Ordering, mpsc, Arc},
        time::Duration,
    };

    let (sender, _receiver) = mpsc::sync_channel(1);
    let gate = Arc::new(DeliveryGate::default());
    gate.stopped.store(true, Ordering::Release);
    let watcher = Watcher::open(Ingress {
        sender,
        state: Arc::new(IngressState::default()),
        gate,
        deadline: Instant::now() + Duration::from_secs(3),
    })?;
    assert_eq!(watcher.watcher.Status()?, DeviceWatcherStatus::Created);
    Ok(())
}
