use crate::abi::*;
use crate::boundary::{invalid, mode, Context};
use crate::custom::driver_result;
use allblue_core::{BleMtu, RawBleCapability, ResolvedProfile, Result, Uuid, WritePropertyMode};
use std::ffi::{c_char, CString};
use std::time::Duration;

pub(super) struct Gatt {
    ctx: Context,
    table: allblue_custom_gatt_t,
}

impl Gatt {
    pub(super) fn new(ctx: Context, table: allblue_custom_gatt_t) -> Result<Self> {
        if table.profile_info.is_none() || table.read_value.is_none() || table.mtu.is_none() {
            return Err(invalid("Incomplete custom GATT capability"));
        }
        Ok(Self { ctx, table })
    }
}

fn uuid(field: &[c_char; 37]) -> Result<Option<Uuid>> {
    let end = field
        .iter()
        .position(|b| *b == 0)
        .ok_or_else(|| invalid("Unterminated profile UUID"))?;
    if end == 0 {
        return Ok(None);
    }
    let bytes = field.map(|b| b as u8);
    std::str::from_utf8(&bytes[..end])
        .map_err(|_| invalid("Invalid profile UUID"))?
        .parse()
        .map(Some)
}
fn uuid_string(value: Uuid) -> Result<CString> {
    CString::new(value.to_string()).map_err(|_| invalid("Invalid GATT UUID"))
}

impl RawBleCapability for Gatt {
    fn profile_info(&self) -> Result<ResolvedProfile> {
        let callback = self
            .table
            .profile_info
            .ok_or_else(|| invalid("Missing profile callback"))?;
        let mut p = allblue_ble_profile_info_t {
            service_uuid: [0; 37],
            write_uuid: [0; 37],
            notify_uuid: [0; 37],
            flow_uuid: [0; 37],
            write_with_response: 0,
            write_mode: 0,
        };
        driver_result(callback(self.ctx.ptr(), &mut p))?;
        Ok(ResolvedProfile {
            service_uuid: uuid(&p.service_uuid)?
                .ok_or_else(|| invalid("Missing profile service UUID"))?,
            write_uuid: uuid(&p.write_uuid)?
                .ok_or_else(|| invalid("Missing profile write UUID"))?,
            notify_uuid: uuid(&p.notify_uuid)?,
            flow_uuid: uuid(&p.flow_uuid)?,
            write_property: match p.write_with_response {
                0 => WritePropertyMode::WithoutResponse,
                1 => WritePropertyMode::WithResponse,
                _ => return Err(invalid("Invalid profile write property")),
            },
            write_mode: mode(p.write_mode)?,
        })
    }

    fn read_value(
        &self,
        characteristic: Uuid,
        service: Option<Uuid>,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        let callback = self
            .table
            .read_value
            .ok_or_else(|| invalid("Missing GATT read callback"))?;
        let id = uuid_string(characteristic)?;
        let service = service.map(uuid_string).transpose()?;
        // Bluetooth Core limits an attribute value to 512 octets.
        let mut bytes = vec![0; 512];
        let mut len = 0;
        driver_result(callback(
            self.ctx.ptr(),
            service.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            id.as_ptr(),
            u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX),
            bytes.as_mut_ptr(),
            bytes.len(),
            &mut len,
        ))?;
        if len > bytes.len() {
            return Err(invalid("GATT value exceeds ATT attribute capacity"));
        }
        bytes.truncate(len);
        Ok(bytes)
    }

    fn mtu(&self, peer_limit: Option<usize>) -> Result<BleMtu> {
        let callback = self
            .table
            .mtu
            .ok_or_else(|| invalid("Missing MTU callback"))?;
        let mut mtu = allblue_ble_mtu_t {
            att_mtu: 0,
            max_write_payload: 0,
            peer_limit: 0,
            effective_payload: 0,
        };
        driver_result(callback(
            self.ctx.ptr(),
            u32::try_from(peer_limit.unwrap_or(0)).unwrap_or(u32::MAX),
            &mut mtu,
        ))?;
        if mtu.effective_payload == 0 {
            return Err(invalid("Missing effective BLE payload"));
        }
        let limit = |v: u32| (v != 0).then_some(v as usize);
        Ok(BleMtu {
            att_mtu: limit(mtu.att_mtu),
            max_write_payload: limit(mtu.max_write_payload),
            peer_limit: limit(mtu.peer_limit),
            effective_payload: mtu.effective_payload as usize,
        })
    }

    fn supports_mtu_updates(&self) -> bool {
        self.table.observes_mtu != 0
    }
}
