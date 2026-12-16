use super::wait::{io, Link};
use crate::{BleAdapterState, BleAdapterState::*, BleObserver};
use allblue_core::{Error, ErrorCode, Result};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::{
    Devices::{
        Enumeration::{DeviceInformation, DeviceWatcher},
        Radios::{Radio, RadioKind, RadioState},
    },
    Foundation::{EventRegistrationToken, TypedEventHandler},
};

fn radios() -> Result<Vec<Radio>> {
    let list = Arc::new(Link::default()).wait(
        Radio::GetRadiosAsync(),
        Some(Instant::now() + Duration::from_secs(2)),
    )?;
    let mut bluetooth = Vec::new();
    for radio in list {
        if radio.Kind().map_err(io)? == RadioKind::Bluetooth {
            bluetooth.push(radio);
        }
    }
    Ok(bluetooth)
}

fn state<'a>(radios: impl IntoIterator<Item = &'a Radio>) -> Result<BleAdapterState> {
    let mut result = Unsupported;
    for radio in radios {
        match radio.State().map_err(io)? {
            RadioState::On => return Ok(On),
            RadioState::Off | RadioState::Disabled if result != Unknown => result = Off,
            _ => result = Unknown,
        }
    }
    Ok(result)
}

fn unavailable(e: Error) -> BleAdapterState {
    if e.code() == ErrorCode::Permission {
        Unauthorized
    } else {
        Unknown
    }
}

pub(super) fn snapshot() -> BleAdapterState {
    radios()
        .and_then(|list| state(&list))
        .unwrap_or_else(unavailable)
}

struct Watch {
    tx: mpsc::Sender<Change>,
    rx: mpsc::Receiver<Change>,
    devices: DeviceWatcher,
    added: Option<EventRegistrationToken>,
    removed: Option<EventRegistrationToken>,
    stopped: Option<EventRegistrationToken>,
    power: Vec<(Radio, EventRegistrationToken)>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(token) = self.added.take() {
            let _ = self.devices.RemoveAdded(token);
        }
        if let Some(token) = self.removed.take() {
            let _ = self.devices.RemoveRemoved(token);
        }
        if let Some(token) = self.stopped.take() {
            let _ = self.devices.RemoveStopped(token);
        }
        let _ = self.devices.Stop();
        for (radio, token) in self.power.drain(..) {
            let _ = radio.RemoveStateChanged(token);
        }
    }
}

enum Change {
    Power,
    Devices,
    Stopped,
}

impl Watch {
    fn start() -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let selector = Radio::GetDeviceSelector().map_err(io)?;
        let devices = DeviceInformation::CreateWatcherAqsFilter(&selector).map_err(io)?;
        let mut watch = Self {
            tx: tx.clone(),
            rx,
            devices,
            added: None,
            removed: None,
            stopped: None,
            power: Vec::new(),
        };
        let added = tx.clone();
        watch.added = Some(
            watch
                .devices
                .Added(&TypedEventHandler::new(move |_, _| {
                    let _ = added.send(Change::Devices);
                    Ok(())
                }))
                .map_err(io)?,
        );
        let removed = tx.clone();
        watch.removed = Some(
            watch
                .devices
                .Removed(&TypedEventHandler::new(move |_, _| {
                    let _ = removed.send(Change::Devices);
                    Ok(())
                }))
                .map_err(io)?,
        );
        let stopped = tx.clone();
        watch.stopped = Some(
            watch
                .devices
                .Stopped(&TypedEventHandler::new(move |_, _| {
                    let _ = stopped.send(Change::Stopped);
                    Ok(())
                }))
                .map_err(io)?,
        );
        watch.devices.Start().map_err(io)?;
        watch.refresh()?;
        Ok(watch)
    }

    fn refresh(&mut self) -> Result<()> {
        for (radio, token) in self.power.drain(..) {
            let _ = radio.RemoveStateChanged(token);
        }
        for radio in radios()? {
            let changed = self.tx.clone();
            let token = radio
                .StateChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = changed.send(Change::Power);
                    Ok(())
                }))
                .map_err(io)?;
            self.power.push((radio, token));
        }
        Ok(())
    }

    fn current(&self) -> Result<BleAdapterState> {
        state(self.power.iter().map(|(radio, _)| radio))
    }
}

fn subscribe() -> (Option<Watch>, BleAdapterState) {
    match Watch::start().and_then(|watch| Ok((watch.current()?, watch))) {
        Ok((initial, watch)) => (Some(watch), initial),
        Err(error) => (None, unavailable(error)),
    }
}

pub(crate) fn watch_adapter_state() -> Result<BleObserver<BleAdapterState>> {
    let (mut source, initial) = subscribe();
    BleObserver::from_changes(initial, move |cancelled| {
        while !cancelled(Duration::ZERO) {
            if let Some(watch) = &mut source {
                let value = match watch.rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(Change::Power) => watch.current(),
                    Ok(Change::Devices) => watch.refresh().and_then(|_| watch.current()),
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    _ => Err(Error::disconnected()),
                };
                return Ok(value.unwrap_or_else(|error| {
                    source = None;
                    unavailable(error)
                }));
            }
            if cancelled(Duration::from_secs(2)) {
                break;
            }
            let (watch, state) = subscribe();
            source = watch;
            return Ok(state);
        }
        Err(Error::cancelled("Radio watch cancelled"))
    })
}
