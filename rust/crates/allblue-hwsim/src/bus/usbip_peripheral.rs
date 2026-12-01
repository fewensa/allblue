use crate::twins::*;

/// A USB/IP export owns one firmware instance for the lifetime of the port.
pub enum UsbPeripheral {
    Printer(UsbPrinter0x07Twin),
    Vendor(UsbVendor0xFFTwin),
    Ftdi(FtdiChipTwin),
    Cp210x(Cp210xChipTwin),
    Ch340(Ch340ChipTwin),
    CdcAcm(CdcAcmChipTwin),
}

macro_rules! device {
    ($dev:expr, $t:ident => $op:expr) => {
        match $dev {
            UsbPeripheral::Printer($t) => $op,
            UsbPeripheral::Vendor($t) => $op,
            UsbPeripheral::Ftdi($t) => $op,
            UsbPeripheral::Cp210x($t) => $op,
            UsbPeripheral::Ch340($t) => $op,
            UsbPeripheral::CdcAcm($t) => $op,
        }
    };
}

impl UsbPeripheral {
    pub fn identity(&self) -> &UsbDeviceIdentity {
        device!(self, t => t.identity())
    }
    pub fn interfaces(&self) -> &[UsbInterfaceDesc] {
        device!(self, t => t.interfaces())
    }

    pub(super) fn transfer(
        &mut self,
        ep: u8,
        setup: UsbSetupPacket,
        buffer: &[u8],
        limit: usize,
    ) -> TwinResult<(usize, Vec<u8>)> {
        if ep & 0x7f == 0 {
            let bytes = device!(self, t => t.control_transfer(setup, buffer))?;
            return Ok((if ep == 0 { buffer.len() } else { bytes.len() }, bytes));
        }
        let mps = self
            .interfaces()
            .iter()
            .flat_map(|i| &i.endpoints)
            .find(|e| e.address == ep)
            .ok_or(TwinError::InvalidEndpoint(ep))?
            .max_packet_size as usize;
        if ep & 0x80 == 0 {
            let n = match self {
                Self::Printer(t) => t.bulk_out(ep, buffer),
                Self::Vendor(t) => t.bulk_out(ep, buffer),
                Self::Ftdi(t) => t.bulk_out(buffer),
                Self::Cp210x(t) => t.bulk_out(buffer),
                Self::Ch340(t) => t.bulk_out(buffer),
                Self::CdcAcm(t) => t.bulk_out(buffer),
            }?;
            return Ok((n, Vec::new()));
        }
        let data = match self {
            Self::Printer(t) => t.bulk_in(ep, limit)?,
            Self::Vendor(t) => t.bulk_in(ep, limit)?,
            Self::Cp210x(t) => t.bulk_in(limit)?,
            Self::Ch340(t) => t.bulk_in(limit)?,
            Self::CdcAcm(t) => t.bulk_in(limit)?,
            Self::Ftdi(t) => {
                if limit < mps {
                    return Err(TwinError::Stalled);
                }
                let mut data = Vec::new();
                while limit - data.len() >= mps {
                    let packet = t.bulk_in_packet()?;
                    if packet.len() == 2 {
                        break;
                    }
                    data.extend_from_slice(&packet);
                    if packet.len() < mps {
                        break;
                    }
                }
                data
            }
        };
        if data.is_empty() && limit != 0 {
            return Err(TwinError::NakBackpressure);
        }
        Ok((data.len(), data))
    }
}
