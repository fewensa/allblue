import { InternalError } from './Errors';
import { NetDetail, NetDevice, NetProtocol, TcpEndpoint, UdpEndpoint } from './NetTypes';
import { BleEndpoint, ClassicEndpoint, Endpoint, SerialEndpoint, UsbEndpoint } from './Options';
import { ConcreteTransport, Transport } from './Wire';

export interface ManufacturerData { readonly companyId: number; readonly data: Uint8Array }
export interface BleDetail {
  readonly kind: Transport;
  readonly rssi: number;
  readonly connectable: boolean;
  readonly serviceUuids: readonly string[];
  readonly localName?: string;
  readonly address?: string;
  readonly txPowerDbm?: number;
  readonly serviceData?: Record<string, Uint8Array>;
  readonly manufacturerData: readonly ManufacturerData[];
}
export interface ClassicDetail {
  readonly kind: Transport;
  readonly paired: boolean;
  readonly rssi?: number;
  readonly sppUuids: readonly string[];
  readonly mfiProtocols: readonly string[];
}
export interface UsbDetail {
  readonly kind: Transport;
  readonly vid: number;
  readonly pid: number;
  readonly serialNumber?: string;
  readonly interfaceNumber?: number;
}
export interface SerialDetail {
  readonly kind: Transport;
  readonly path: string;
  readonly vid?: number;
  readonly pid?: number;
  readonly serialNumber?: string;
}
export type DeviceDetail = BleDetail | ClassicDetail | UsbDetail | SerialDetail | NetDetail;

export interface DeviceRecord {
  readonly id: string;
  readonly name: string | null;
  readonly detail: DeviceDetail;
}
export interface AccessoryEvent { readonly attached: boolean; readonly device: ALLBlueDevice }

export function deviceText(value?: string | null): string | undefined {
  const text = value?.split('\0', 1)[0];
  return text === '' ? undefined : text;
}

export class ALLBlueDevice {
  readonly id: string;
  readonly name: string | null;
  readonly transport: ConcreteTransport;
  readonly detail: DeviceDetail;

  constructor(record: DeviceRecord) {
    const id = deviceText(record.id);
    if (id === undefined) throw new InternalError('Native device has no identity');
    this.id = id;
    const detail = record.detail;
    const net = detail.kind === Transport.Net ? detail as NetDetail : undefined;
    const netName = deviceText(net?.serviceInstanceName) ?? deviceText(net?.hostname);
    this.name = deviceText(record.name) ?? netName ?? null;
    this.transport = record.detail.kind;
    this.detail = cleanDetail(record.detail);
  }

  toEndpoint(): Endpoint {
    const detail = this.detail;
    switch (detail.kind) {
      case Transport.Ble: {
        const endpoint: BleEndpoint = { transport: Transport.Ble, deviceId: this.id };
        return endpoint;
      }
      case Transport.Classic: {
        const endpoint: ClassicEndpoint = { transport: Transport.Classic, deviceId: this.id };
        return endpoint;
      }
      case Transport.Usb: {
        const usb = detail as UsbDetail;
        const endpoint: UsbEndpoint = { transport: Transport.Usb, deviceId: this.id, vid: usb.vid,
          pid: usb.pid, serialNumber: usb.serialNumber, interfaceNumber: usb.interfaceNumber };
        return endpoint;
      }
      case Transport.Serial: {
        const serial = detail as SerialDetail;
        const endpoint: SerialEndpoint = { transport: Transport.Serial, path: serial.path, vid: serial.vid, pid: serial.pid };
        return endpoint;
      }
      case Transport.Net:
        return netEndpoint(detail as NetDetail);
      default:
        throw new InternalError('Native device has an invalid transport');
    }
  }
}

function cleanDetail(detail: DeviceDetail): DeviceDetail {
  switch (detail.kind) {
    case Transport.Ble: {
      const raw = detail as BleDetail;
      const clean: BleDetail = {
        kind: Transport.Ble, rssi: raw.rssi, connectable: raw.connectable, serviceUuids: raw.serviceUuids,
        localName: deviceText(raw.localName), address: deviceText(raw.address), txPowerDbm: raw.txPowerDbm,
        serviceData: raw.serviceData, manufacturerData: raw.manufacturerData,
      };
      return clean;
    }
    case Transport.Usb: {
      const raw = detail as UsbDetail;
      const clean: UsbDetail = {
        kind: Transport.Usb, vid: raw.vid, pid: raw.pid, interfaceNumber: raw.interfaceNumber,
        serialNumber: deviceText(raw.serialNumber),
      };
      return clean;
    }
    case Transport.Serial: {
      const raw = detail as SerialDetail;
      const clean: SerialDetail = { kind: Transport.Serial, path: deviceText(raw.path) ?? '',
        vid: raw.vid, pid: raw.pid, serialNumber: deviceText(raw.serialNumber) };
      return clean;
    }
    case Transport.Net:
      return cleanNetDetail(detail as NetDetail);
    default:
      return detail;
  }
}

function cleanNetDetail(detail: NetDetail): NetDetail {
  return {
    kind: Transport.Net, host: detail.host, port: detail.port, protocol: detail.protocol, bind: detail.bind,
    hostname: deviceText(detail.hostname), serviceInstanceName: deviceText(detail.serviceInstanceName),
    serviceType: deviceText(detail.serviceType), txtRecords: detail.txtRecords, rawProbeResponse: detail.rawProbeResponse,
  };
}

function netEndpoint(detail: NetDetail): TcpEndpoint | UdpEndpoint {
  if (detail.protocol === NetProtocol.Tcp) {
    const endpoint: TcpEndpoint = { transport: Transport.Net, protocol: NetProtocol.Tcp, host: detail.host, port: detail.port, bind: detail.bind };
    return endpoint;
  }
  const endpoint: UdpEndpoint = {
    transport: Transport.Net, protocol: NetProtocol.Udp, remoteHost: detail.host, remotePort: detail.port, bind: detail.bind,
  };
  return endpoint;
}

export function netDevice(detail: NetDetail): NetDevice {
  const host = detail.host.includes(':') ? '[' + detail.host + ']' : detail.host;
  const clean = cleanNetDetail(detail);
  return {
    id: detail.protocol + '://' + host + ':' + detail.port,
    name: clean.serviceInstanceName ?? clean.hostname ?? null,
    transport: Transport.Net,
    detail: clean,
    toEndpoint: (): TcpEndpoint | UdpEndpoint => netEndpoint(clean),
  };
}
