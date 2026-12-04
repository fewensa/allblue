#![forbid(unsafe_code)]

use crate::{BleEndpoint, BleProfile, CustomProfile, Uuid, WritePropertyMode};
use allblue_core::{Error, ErrorCode, Result, WriteMode};

const FF00: Uuid = Uuid::assigned(0xff00);
const FF01: Uuid = Uuid::assigned(0xff01);
const FF02: Uuid = Uuid::assigned(0xff02);
const FF03: Uuid = Uuid::assigned(0xff03);
const FSC: Uuid = Uuid(0x49535343_fe7d_4ae5_8fa9_9fafd205e455);
const FSC_RX: Uuid = Uuid(0x49535343_8841_43f4_a8d4_ecbe34729bb3);
const FSC_TX: Uuid = Uuid(0x49535343_1e4d_4bd9_ba61_23c647249616);
const FSC_COMBINED: Uuid = Uuid(0x49535343_aca3_481c_91ec_d85e28a60318);
const NUS: Uuid = Uuid(0x6e400001_b5a3_f393_e0a9_e50e24dcca9e);
const NUS_RX: Uuid = Uuid(0x6e400002_b5a3_f393_e0a9_e50e24dcca9e);
const NUS_TX: Uuid = Uuid(0x6e400003_b5a3_f393_e0a9_e50e24dcca9e);

#[derive(Clone, Debug)]
pub struct DiscoveredService {
    pub uuid: Uuid,
    pub characteristics: Vec<Characteristic>,
}

#[derive(Clone, Debug)]
pub struct Characteristic {
    pub uuid: Uuid,
    /// GATT characteristic declaration property bits.
    pub properties: u8,
}

impl Characteristic {
    pub const READ: u8 = 0x02;
    pub fn can_read(&self) -> bool {
        self.properties & Self::READ != 0
    }

    pub const WRITE_WITHOUT_RESPONSE: u8 = 0x04;
    pub const WRITE: u8 = 0x08;
    pub const NOTIFY: u8 = 0x10;
    pub const INDICATE: u8 = 0x20;

    pub(crate) fn notifiable(&self) -> bool {
        self.properties & (Self::NOTIFY | Self::INDICATE) != 0
    }

    pub(crate) fn write_property(&self, mode: WritePropertyMode) -> Option<WritePropertyMode> {
        use WritePropertyMode::*;
        if mode != WithResponse && self.properties & Self::WRITE_WITHOUT_RESPONSE != 0 {
            Some(WithoutResponse)
        } else if mode != WithoutResponse && self.properties & Self::WRITE != 0 {
            Some(WithResponse)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedProfile {
    pub service_uuid: Uuid,
    pub write_uuid: Uuid,
    pub write_property: WritePropertyMode,
    pub notify_uuid: Option<Uuid>,
    pub flow_uuid: Option<Uuid>,
    pub write_mode: WriteMode,
}

impl DiscoveredService {
    fn notification(&self, uuid: Uuid) -> Option<Uuid> {
        self.characteristics
            .iter()
            .find(|c| c.uuid == uuid && c.notifiable())
            .map(|c| c.uuid)
    }

    fn pair(
        &self,
        write: Uuid,
        notify: Option<Uuid>,
        property: WritePropertyMode,
    ) -> Option<ResolvedProfile> {
        let write_property = self
            .characteristics
            .iter()
            .filter(|c| c.uuid == write)
            .find_map(|c| c.write_property(property))?;
        if let Some(uuid) = notify {
            self.notification(uuid)?;
        }
        Some(ResolvedProfile {
            service_uuid: self.uuid,
            write_uuid: write,
            write_property,
            notify_uuid: notify,
            flow_uuid: None,
            write_mode: WriteMode::Chunked,
        })
    }

    fn known(&self) -> Option<ResolvedProfile> {
        use WritePropertyMode::Auto;
        match self.uuid {
            FF00 => {
                let mut p = self.pair(FF02, Some(FF01), WritePropertyMode::WithoutResponse)?;
                p.flow_uuid = self.notification(FF03);
                if p.flow_uuid.is_some() {
                    p.write_mode = WriteMode::IvtFf03;
                }
                Some(p)
            }
            FSC => self
                .pair(FSC_RX, Some(FSC_TX), Auto)
                .or_else(|| self.pair(FSC_COMBINED, Some(FSC_COMBINED), Auto)),
            NUS => self.pair(NUS_RX, Some(NUS_TX), Auto),
            _ => None,
        }
    }

    fn generic(&self) -> Option<ResolvedProfile> {
        if [0x1800, 0x1801, 0x180a, 0x180f]
            .map(Uuid::assigned)
            .contains(&self.uuid)
        {
            return None;
        }
        self.scoped(WritePropertyMode::Auto, None, None)
    }

    fn scoped(
        &self,
        property: WritePropertyMode,
        notify: Option<Uuid>,
        flow: Option<Uuid>,
    ) -> Option<ResolvedProfile> {
        let write = self
            .characteristics
            .iter()
            .find(|c| c.write_property(property).is_some())?;
        let notify = notify.or_else(|| {
            self.characteristics
                .iter()
                .find(|c| c.notifiable() && Some(c.uuid) != flow)
                .map(|c| c.uuid)
        });
        self.custom(&CustomProfile {
            service_uuid: self.uuid,
            write_uuid: write.uuid,
            notify_uuid: notify,
            flow_uuid: flow,
            write_property: property,
        })
    }

    fn custom(&self, custom: &CustomProfile) -> Option<ResolvedProfile> {
        let mut p = self.pair(custom.write_uuid, custom.notify_uuid, custom.write_property)?;
        if let Some(flow) = custom.flow_uuid {
            p.flow_uuid = Some(self.notification(flow)?);
        }
        Some(p)
    }
}

/// Resolves all characteristics within a single service before subscribing.
pub fn resolve_gatt_profile(
    services: &[DiscoveredService],
    endpoint: &BleEndpoint,
) -> Result<ResolvedProfile> {
    let known = |uuid| {
        services
            .iter()
            .filter(|s| s.uuid == uuid)
            .find_map(DiscoveredService::known)
    };
    let mut profile = match endpoint.profile {
        BleProfile::Auto | BleProfile::Custom if endpoint.service_uuid.is_some() => {
            if endpoint.flow_uuid.is_some() && endpoint.flow_uuid == endpoint.notify_uuid {
                return Err(Error::new(
                    ErrorCode::InvalidArg,
                    "Flow and data notifications must be distinct",
                ));
            }
            services
                .iter()
                .filter(|s| Some(s.uuid) == endpoint.service_uuid)
                .find_map(|s| {
                    s.scoped(
                        endpoint.write_property,
                        endpoint.notify_uuid,
                        endpoint.flow_uuid,
                    )
                })
        }
        BleProfile::Auto if !endpoint.profile_candidates.is_empty() => crate::candidates::resolve(
            &endpoint.profile_candidates,
            services,
            endpoint.write_property,
        )?,
        BleProfile::Auto
            if endpoint.service_selection_order
                == crate::BleServiceSelectionOrder::DeclarationOrder =>
        {
            services
                .iter()
                .find_map(|s| s.known().or_else(|| s.generic()))
        }
        BleProfile::Auto => [FF00, FSC, NUS]
            .into_iter()
            .find_map(known)
            .or_else(|| services.iter().find_map(DiscoveredService::generic)),
        BleProfile::IvtFf00 => known(FF00),
        BleProfile::FscUart => known(FSC),
        BleProfile::Custom => {
            let custom = endpoint.custom_profile.as_ref().ok_or_else(|| {
                Error::new(
                    ErrorCode::InvalidArg,
                    "Custom profile requires characteristic UUIDs",
                )
            })?;
            if custom.flow_uuid.is_some() && custom.flow_uuid == custom.notify_uuid {
                return Err(Error::new(
                    ErrorCode::InvalidArg,
                    "Flow and data notifications must be distinct",
                ));
            }
            services
                .iter()
                .filter(|s| s.uuid == custom.service_uuid)
                .find_map(|s| s.custom(custom))
        }
    }
    .ok_or_else(|| Error::new(ErrorCode::NotFound, "No matching GATT characteristics"))?;

    profile.write_mode = endpoint.channel.write_mode.resolve(profile.write_mode);
    if endpoint.profile != BleProfile::Custom
        && profile.service_uuid == FF00
        && profile.flow_uuid.is_none()
        && matches!(profile.write_mode, WriteMode::Default | WriteMode::IvtFf03)
    {
        profile.write_mode = WriteMode::Chunked;
    }
    if matches!(
        profile.write_mode,
        WriteMode::IvtFf03 | WriteMode::CustomFlow
    ) && profile.flow_uuid.is_none()
    {
        return Err(Error::new(
            ErrorCode::NotFound,
            "Credit-based write requires a flow characteristic",
        ));
    }
    if profile.write_mode == WriteMode::CustomFlow && endpoint.channel.custom_flow.is_none() {
        return Err(Error::new(
            ErrorCode::InvalidArg,
            "Custom flow requires a controller",
        ));
    }
    Ok(profile)
}
