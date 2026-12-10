import { sanitizeDeviceText } from './DeviceText';

export interface BleAdvertisement {
  id: string;
  address: string;
  name?: string;
  local_name?: string;
  rssi: number;
  connectable: boolean;
  tx_power_level?: number;
  service_uuids: string[];
  manufacturer_data: [number, number[]][];
  service_data: [string, number[]][];
}

function adUuid(data: Uint8Array, offset: number, size: number): string {
  let hex = '';
  for (let i = offset + size - 1; i >= offset; i--) {
    hex += data[i].toString(16).padStart(2, '0');
  }
  if (size === 2) hex = '0000' + hex;
  if (size !== 16) return hex + '-0000-1000-8000-00805f9b34fb';
  return hex.substring(0, 8) + '-' + hex.substring(8, 12) + '-' + hex.substring(12, 16) +
    '-' + hex.substring(16, 20) + '-' + hex.substring(20);
}

export function parseAdvertisement(
  id: string, rssi: number, data: Uint8Array, name: string | undefined, connectable: boolean
): BleAdvertisement {
  const deviceName = sanitizeDeviceText(name);
  const ad: BleAdvertisement = {
    id: id, address: id, name: deviceName, local_name: deviceName, rssi: rssi, connectable: connectable,
    service_uuids: [], manufacturer_data: [], service_data: []
  };
  for (let offset = 0; offset < data.length;) {
    const length = data[offset];
    const end = offset + 1 + length;
    if (length === 0 || end > data.length) break;
    const type = data[offset + 1];
    const start = offset + 2;
    const size = end - start;
    if (type >= 2 && type <= 7) {
      const width = type < 4 ? 2 : type < 6 ? 4 : 16;
      for (let i = start; i + width <= end; i += width) {
        const uuid = adUuid(data, i, width);
        if (!ad.service_uuids.includes(uuid)) ad.service_uuids.push(uuid);
      }
    } else if (type === 0x0a && size === 1) {
      ad.tx_power_level = data[start] < 128 ? data[start] : data[start] - 256;
    } else if (type === 0xff && size >= 2) {
      ad.manufacturer_data.push([data[start] + 256 * data[start + 1], Array.from(data.subarray(start + 2, end))]);
    } else if (type === 0x16 || type === 0x20 || type === 0x21) {
      const width = type === 0x16 ? 2 : type === 0x20 ? 4 : 16;
      if (size >= width) {
        ad.service_data.push([adUuid(data, start, width), Array.from(data.subarray(start + width, end))]);
      }
    }
    offset = end;
  }
  return ad;
}
