//! USB host descriptors and a scoped pipe shared by USB, serial and HID.
use super::{
    self as ohos, Error, ErrorCode, Handle, Op, Request, Result, Value, COMMAND_TIMEOUT, IO_POLL,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub address: u8,
    pub kind: u8,
    pub max_packet_size: usize,
}

#[derive(Clone, Debug)]
pub struct Interface {
    pub number: u8,
    pub alternate: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub configuration: u8,
    pub endpoints: Vec<Endpoint>,
}

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub vid: u16,
    pub pid: u16,
    pub name: Option<String>,
    pub manufacturer: Option<String>,
    pub serial_number: Option<String>,
    pub release_number: u16,
    pub interfaces: Vec<Interface>,
}

fn required<T: TryFrom<u64>>(v: &Value, key: &str) -> Result<T> {
    ohos::number(&v[key]).ok_or_else(|| ohos::invalid_reply(format!("invalid USB {key}")))
}

fn endpoint(v: &Value) -> Result<Endpoint> {
    Ok(Endpoint {
        address: required(v, "address")?,
        kind: required(v, "kind")?,
        max_packet_size: required(v, "max_packet_size")?,
    })
}

fn interface(v: &Value) -> Result<Interface> {
    Ok(Interface {
        number: required(v, "number")?,
        alternate: required(v, "alternate")?,
        class: required(v, "class")?,
        subclass: ohos::number(&v["subclass"]).unwrap_or(0),
        protocol: ohos::number(&v["protocol"]).unwrap_or(0),
        configuration: ohos::number(&v["configuration"]).unwrap_or(1),
        endpoints: ohos::records(&v["endpoints"])?
            .iter()
            .map(endpoint)
            .collect::<Result<_>>()?,
    })
}

fn device(v: &Value) -> Result<Device> {
    Ok(Device {
        id: ohos::identifier(v)?.to_owned(),
        vid: required(v, "vid")?,
        pid: required(v, "pid")?,
        name: ohos::device_text(&v["name"]),
        manufacturer: ohos::device_text(&v["manufacturer"]),
        serial_number: ohos::device_text(&v["serial_number"]),
        release_number: ohos::number(&v["release_number"]).unwrap_or_default(),
        interfaces: ohos::records(&v["interfaces"])?
            .iter()
            .map(interface)
            .collect::<Result<_>>()?,
    })
}

pub fn devices() -> Result<Vec<Device>> {
    devices_with_timeout(COMMAND_TIMEOUT)
}

pub fn devices_with_timeout(timeout: Duration) -> Result<Vec<Device>> {
    let v = ohos::host()?
        .call(
            Op::UsbList,
            Request {
                timeout,
                ..Request::default()
            },
        )?
        .json()?;
    ohos::records(&v)?.iter().map(device).collect()
}

pub fn right(id: &str, interactive: bool, timeout: Duration) -> Result<()> {
    ohos::host()?
        .call(
            Op::UsbRight,
            Request {
                text: id,
                timeout,
                flags: u32::from(interactive),
                ..Request::default()
            },
        )
        .map(drop)
}

pub struct Session {
    handle: Handle,
    claims: Mutex<Option<Vec<u8>>>,
    closing: AtomicBool,
}

impl Session {
    pub fn open(id: &str, configuration: Option<u8>, deadline: Instant) -> Result<Self> {
        right(id, false, remaining(deadline)?)?;
        let handle = ohos::host()?.open(
            Op::UsbConnect,
            Request {
                text: id,
                timeout: remaining(deadline)?,
                ..Request::default()
            },
        )?;
        let session = Self {
            handle,
            claims: Mutex::new(Some(Vec::new())),
            closing: AtomicBool::new(false),
        };
        if let Some(configuration) = configuration {
            session.handle.call(
                Op::UsbSetConfiguration,
                Request {
                    arg0: configuration.into(),
                    timeout: remaining(deadline)?,
                    ..Request::default()
                },
            )?;
        }
        Ok(session)
    }

    pub fn claim(&self, interface: &Interface, deadline: Instant) -> Result<()> {
        let mut state = self.claims.lock().unwrap_or_else(|e| e.into_inner());
        let claims = state.as_mut().ok_or_else(Error::disconnected)?;
        if claims.contains(&interface.number) {
            return Ok(());
        }
        self.handle.call(
            Op::UsbClaim,
            Request {
                arg0: interface.number.into(),
                arg1: interface.alternate.into(),
                timeout: remaining(deadline)?,
                ..Request::default()
            },
        )?;
        claims.push(interface.number);
        Ok(())
    }

    pub fn is_live(&self) -> bool {
        !self.closing.load(Ordering::Acquire) && self.handle.is_live()
    }

    pub fn control(
        &self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        bytes: &mut [u8],
        timeout: Duration,
    ) -> Result<usize> {
        if !self.is_live() {
            return Err(Error::disconnected());
        }
        let input = kind & 0x80 != 0;
        let reply = self.handle.call(
            Op::UsbControl,
            Request {
                arg0: kind.into(),
                arg1: request.into(),
                arg2: value.into(),
                arg3: index.into(),
                data: if input { &[] } else { bytes },
                read_limit: if input { bytes.len() } else { 0 },
                timeout,
                ..Request::default()
            },
        )?;
        if input {
            bytes[..reply.data.len()].copy_from_slice(&reply.data);
            Ok(reply.data.len())
        } else {
            reply.count(bytes.len())
        }
    }

    pub fn read(&self, endpoint: u8, interrupt: bool, limit: usize) -> Result<Vec<u8>> {
        if !self.is_live() {
            return Err(Error::disconnected());
        }
        let op = if interrupt {
            Op::UsbInterrupt
        } else {
            Op::UsbBulk
        };
        Ok(self
            .handle
            .call(
                op,
                Request {
                    arg0: endpoint.into(),
                    read_limit: limit,
                    timeout: IO_POLL,
                    ..Request::default()
                },
            )?
            .data)
    }

    pub fn write(&self, endpoint: u8, interrupt: bool, bytes: &[u8]) -> Result<usize> {
        if !self.is_live() {
            return Err(Error::disconnected());
        }
        let op = if interrupt {
            Op::UsbInterrupt
        } else {
            Op::UsbBulk
        };
        self.handle
            .call(
                op,
                Request {
                    arg0: endpoint.into(),
                    data: bytes,
                    timeout: COMMAND_TIMEOUT,
                    ..Request::default()
                },
            )?
            .count(bytes.len())
    }

    pub fn close(&self) -> Result<()> {
        self.closing.store(true, Ordering::Release);
        let claims = self.claims.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(claims) = claims else {
            return Ok(());
        };
        let _ = self.handle.cancel();
        for arg0 in claims.into_iter().rev() {
            let _ = self.handle.call(
                Op::UsbRelease,
                Request {
                    arg0: arg0.into(),
                    timeout: COMMAND_TIMEOUT,
                    ..Request::default()
                },
            );
        }
        self.handle.close()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

pub fn remaining(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(Error::timeout)
}

pub fn deadline(timeout: Duration) -> Result<Instant> {
    Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| Error::new(ErrorCode::InvalidArg, "USB timeout out of range"))
}
