use super::event::{Peripheral, Service};
use allblue_pal::objc_ext::RetainedObjcPtr as Retained;
use objc2::{runtime::AnyObject, Message};
use objc2_core_bluetooth::*;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSNumber, NSString};

pub(super) fn id(p: &CBPeripheral) -> String {
    // SAFETY: The caller holds the peripheral on its manager's queue.
    unsafe { p.identifier() }.UUIDString().to_string()
}

pub(super) fn snapshot(p: &CBPeripheral) -> Peripheral {
    Peripheral {
        id: id(p),
        // SAFETY: Reading the name of the retained peripheral on its delegate queue.
        name: unsafe { p.name() }.map(|s| s.to_string()),
        local_name: None,
        tx_power_level: None,
        service_data: Vec::new(),
        rssi: 0,
        connectable: true,
        services: vec![],
        manufacturer: None,
    }
}

pub(super) fn advertisement(
    p: &CBPeripheral,
    ad: &NSDictionary<NSString, AnyObject>,
    rssi: &NSNumber,
) -> Peripheral {
    let mut result = snapshot(p);
    result.rssi = rssi.shortValue();
    // SAFETY: CoreBluetooth exports these immutable keys for this delegate dictionary.
    let (name, services, data, connectable) = unsafe {
        (
            CBAdvertisementDataLocalNameKey,
            CBAdvertisementDataServiceUUIDsKey,
            CBAdvertisementDataManufacturerDataKey,
            CBAdvertisementDataIsConnectable,
        )
    };
    if let Some(name) = ad
        .objectForKey(name)
        .and_then(|o| o.downcast::<NSString>().ok())
    {
        result.local_name = Some(name.to_string());
    }
    if let Some(list) = ad
        .objectForKey(services)
        .and_then(|o| o.downcast::<NSArray>().ok())
    {
        for entry in list.to_vec() {
            if let Some(uuid) = entry.downcast_ref::<CBUUID>() {
                // SAFETY: The advertisement value has been checked to be a CBUUID.
                result
                    .services
                    .push(unsafe { uuid.UUIDString() }.to_string());
            }
        }
    }
    // SAFETY: CoreBluetooth provides these keys in the discovery dictionary.
    let (power, service_data) = unsafe {
        (
            CBAdvertisementDataTxPowerLevelKey,
            CBAdvertisementDataServiceDataKey,
        )
    };
    result.tx_power_level = ad
        .objectForKey(power)
        .and_then(|v| v.downcast::<NSNumber>().ok())
        .map(|n| n.shortValue());
    if let Some(fields) = ad
        .objectForKey(service_data)
        .and_then(|v| v.downcast::<NSDictionary>().ok())
    {
        let (keys, values) = fields.to_vecs();
        for (key, value) in keys.iter().zip(values.iter()) {
            if let (Some(uuid), Some(data)) =
                (key.downcast_ref::<CBUUID>(), value.downcast_ref::<NSData>())
            {
                // SAFETY: the dictionary key was checked to be a CBUUID.
                let id = unsafe { uuid.UUIDString() }.to_string();
                if let Ok(id) = id.parse::<crate::Uuid>() {
                    result.service_data.push((id.to_string(), data.to_vec()));
                }
            }
        }
    }
    result.connectable = ad
        .objectForKey(connectable)
        .and_then(|o| o.downcast::<NSNumber>().ok())
        .is_some_and(|n| n.boolValue());
    result.manufacturer = ad
        .objectForKey(data)
        .and_then(|o| o.downcast::<NSData>().ok())
        .map(|b| b.to_vec());
    result
}

pub(super) fn collect(
    p: &CBPeripheral,
    handles: &mut Vec<Retained<CBCharacteristic>>,
) -> Vec<Service> {
    let mut result = vec![];
    // SAFETY: Service and characteristic discovery has finished on the delegate queue.
    unsafe {
        for service in p.services().iter().flat_map(|s| s.to_vec()) {
            let mut characteristics = vec![];
            for c in service.characteristics().iter().flat_map(|c| c.to_vec()) {
                let index = handles
                    .iter()
                    .position(|old| std::ptr::eq(&**old, &*c))
                    .unwrap_or_else(|| {
                        handles.push(c.retain());
                        handles.len() - 1
                    });
                characteristics.push((
                    index,
                    c.UUID().UUIDString().to_string(),
                    c.properties().0 as u8,
                ));
            }
            result.push(Service {
                uuid: service.UUID().UUIDString().to_string(),
                characteristics,
            });
        }
    }
    result
}
