use crate::discovery::ScanSink;
use crate::{
    ClassicBackend, ClassicConnection, ClassicDevice, ClassicDiscoveryOptions, ClassicEndpoint,
};
use allblue_core::ohos::{self, Handle, Op, Request, Value, COMMAND_TIMEOUT};
use allblue_core::{ClassicDetail, DiscoveryBackend, ErrorCode, Result};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Default)]
pub struct OhosClassic;

fn device(v: &Value) -> Result<ClassicDevice> {
    let spp_uuids = v["spp_uuids"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| {
            v.as_str()
                .and_then(|id| crate::Uuid::parse_str(id).ok())
                .map(|id| id.to_string())
                .ok_or_else(|| ohos::invalid_reply("invalid SPP UUID"))
        })
        .collect::<Result<_>>()?;
    Ok(ClassicDevice {
        id: ohos::identifier(v)?.to_owned(),
        name: ohos::device_text(&v["name"]),
        detail: ClassicDetail {
            paired: v["paired"].as_bool().unwrap_or_default(),
            class_of_device: ohos::number(&v["class_of_device"]),
            rssi: v["rssi"].as_i64().and_then(|n| i16::try_from(n).ok()),
            spp_uuids,
            mfi_protocols: Vec::new(),
        },
    })
}

pub fn pair(id: &str, timeout: Duration) -> Result<()> {
    ohos::host()?
        .call(
            Op::ClassicPair,
            Request {
                text: id,
                timeout,
                ..Request::default()
            },
        )
        .map(drop)
        .map_err(Into::into)
}

impl ClassicBackend for OhosClassic {
    fn devices(&self) -> Result<Vec<ClassicDevice>> {
        let data = ohos::host()?
            .call(
                Op::ClassicList,
                Request {
                    timeout: COMMAND_TIMEOUT,
                    ..Request::default()
                },
            )?
            .json()?;
        ohos::records(&data)?.iter().map(device).collect()
    }

    fn start_scan(&self, sink: Arc<dyn ScanSink>) -> Result<Box<dyn DiscoveryBackend>> {
        self.start_scan_with_options(
            sink,
            ClassicDiscoveryOptions {
                include_cached: false,
            },
        )
    }

    fn start_scan_with_options(
        &self,
        sink: Arc<dyn ScanSink>,
        options: ClassicDiscoveryOptions,
    ) -> Result<Box<dyn DiscoveryBackend>> {
        let handle = ohos::host()?.open(
            Op::ClassicScan,
            Request {
                timeout: COMMAND_TIMEOUT,
                ..Request::default()
            },
        )?;
        if options.include_cached {
            for device in self.devices()? {
                sink.found(device);
            }
        }
        let failed = sink.clone();
        let completed = sink.clone();
        ohos::scan(
            handle,
            move |v| {
                sink.found(device(&v)?);
                Ok(())
            },
            move |e| failed.report_error(e),
            move || completed.complete(),
        )
    }

    fn connect(&self, endpoint: &ClassicEndpoint) -> Result<Arc<dyn ClassicConnection>> {
        let handle = ohos::host()?.open(
            Op::ClassicConnect,
            Request {
                text: &endpoint.device_id,
                timeout: endpoint.connect_timeout,
                arg0: endpoint.rfcomm_channel.unwrap_or_default().into(),
                flags: u32::from(endpoint.secure),
                uuid: *endpoint.spp_uuid.as_bytes(),
                ..Request::default()
            },
        )?;
        Ok(Arc::new(Connection(handle)))
    }
}

struct Connection(Handle);

impl ClassicConnection for Connection {
    fn read(&self, buffer: &mut [u8]) -> Result<usize> {
        loop {
            match self.0.read(Op::ClassicRead, buffer) {
                Err(e) if e.code() == ErrorCode::Timeout => continue,
                result => return result.map_err(Into::into),
            }
        }
    }

    fn write(&self, bytes: &[u8]) -> Result<usize> {
        self.0.write(Op::ClassicWrite, bytes).map_err(Into::into)
    }

    fn close(&self) -> Result<()> {
        self.0.close().map_err(Into::into)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ohos.rs"]
mod tests;
