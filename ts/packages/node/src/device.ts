import type { ALLBlueDevice, DeviceDetail, Endpoint } from "@allbluex/core";
export interface RawDevice {
  transport: number; id: string; name: string | null; path: string | null;
  vid: number; pid: number; interfaceNumber: number; serialNumber: string | null;
  localName?: string; address?: string; txPowerDbm?: number; serviceData?: Record<string, Uint8Array>;
  manufacturerData?: { companyId: number; data: Uint8Array }[];
  connectable: number; paired: number; rssi: number; services: string[]; companyId: number; data: Uint8Array;
}
function detailOf(d: RawDevice): Exclude<DeviceDetail, {kind: "net"}> {
  const serial = d.serialNumber === null ? {} : { serialNumber: d.serialNumber };
  switch (d.transport) {
    case 1: return { kind: "ble", rssi: d.rssi, connectable: !!d.connectable,
      ...(d.localName === undefined ? {} : { localName: d.localName }),
      ...(d.address === undefined ? {} : { address: d.address }),
      ...(d.txPowerDbm === undefined ? {} : { txPowerDbm: d.txPowerDbm }),
      ...(d.serviceData === undefined ? {} : { serviceData: d.serviceData }),
      serviceUuids: d.services, manufacturerData: d.manufacturerData ?? (d.data.length ? [{ companyId: d.companyId, data: d.data }] : []) };
    case 2: {
      const uuid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i;
      return { kind: "classic", paired: !!d.paired, rssi: d.rssi,
        sppUuids: d.services.filter(s => uuid.test(s)), mfiProtocols: d.services.filter(s => !uuid.test(s)) };
    }
    case 3: return { kind: "usb", vid: d.vid, pid: d.pid, ...serial,
      ...(d.interfaceNumber >= 0 ? { interfaceNumber: d.interfaceNumber } : {}) };
    case 4: return { kind: "serial", path: d.path ?? d.id, ...serial,
      ...(d.vid ? { vid: d.vid } : {}), ...(d.pid ? { pid: d.pid } : {}) };
    default: throw new Error("Unknown device transport");
  }
}
export function toDevice(d: RawDevice): ALLBlueDevice {
  const detail = detailOf(d);
  return { id: d.id, name: d.name, transport: detail.kind, detail,
    toEndpoint(): Endpoint {
      switch (detail.kind) {
        case "ble": return { transport: "ble", deviceId: d.id };
        case "classic": return { transport: "classic", deviceId: d.id };
        case "usb": { const { kind, ...options } = detail; return { transport: kind, deviceId: d.id, ...options }; }
        case "serial": return { transport: "serial", path: detail.path,
          ...(detail.vid === undefined ? {} : { vid: detail.vid }),
          ...(detail.pid === undefined ? {} : { pid: detail.pid }) };
      }
    },
  };
}
