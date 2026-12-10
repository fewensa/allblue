import type { NativeBinding, NativeBleMtu, NativeBleProfile, NativeDevice, NativeEndpoint, NativeHidDevice,
  NativeNetDevice, NativeNetInterface, NativePacket, NativeWriteReport as BridgeWriteReport } from 'liballblue_ohos_napi.so';
import { Packet, PacketKind } from './ChannelTypes';
import { BleDetail, ClassicDetail, DeviceRecord, ManufacturerData, SerialDetail, UsbDetail, netDevice } from './Device';
import { InternalError } from './Errors';
import { NativeHidInfo, NativeStatusError, NativeWriteReport } from './Native';
import { NetDetail, NetInterface, NetInterfaceKind, NetProtocol, NetworkBinding } from './NetTypes';
import { BleEndpoint, BleMtu, BleProfileInfo, ClassicEndpoint, Endpoint, SerialEndpoint, UsbEndpoint } from './Options';
import { BleAdapterState, Transport, WriteMode } from './Wire';

const adapters = [BleAdapterState.Unknown, BleAdapterState.On, BleAdapterState.Off,
  BleAdapterState.Unauthorized, BleAdapterState.Unsupported];
const interfaceKinds = [NetInterfaceKind.Unknown, NetInterfaceKind.Wifi, NetInterfaceKind.Ethernet,
  NetInterfaceKind.Cellular, NetInterfaceKind.Loopback, NetInterfaceKind.Tunnel];

export function bleAdapter(raw: number): BleAdapterState { return adapters[raw] ?? BleAdapterState.Unknown; }

export function writeReport(raw: BridgeWriteReport): NativeWriteReport {
  return { outcome: raw.outcome, confirmation: raw.confirmation, confirmedBytes: raw.confirmedBytes,
    submittedUnknownBytes: raw.submittedUnknownBytes ?? null, unsubmittedBytes: raw.unsubmittedBytes,
    observesSubmission: raw.observesSubmission,
    error: raw.status === 0 ? undefined : new NativeStatusError(raw.status, raw.message ?? 'ALLBlue write failed') };
}

export function packet(raw: NativePacket): Packet {
  return { kind: raw.kind === 1 ? PacketKind.FlowControl : PacketKind.Data, data: raw.data,
    serviceUuid: raw.serviceUuid, characteristicUuid: raw.characteristicUuid, source: raw.source,
    remoteIp: raw.remoteIp, remotePort: raw.remotePort };
}

export function bleMtu(raw: NativeBleMtu): BleMtu {
  return { attMtu: raw.attMtu || undefined, maxWritePayload: raw.maxWritePayload || undefined,
    peerLimit: raw.peerLimit || undefined, effectivePayload: raw.effectivePayload };
}

function writeMode(code: number): WriteMode {
  switch (code) {
    case 1: return WriteMode.SinglePacket;
    case 2: return WriteMode.Chunked;
    case 3: return WriteMode.IvtFf03;
    case 1000: return WriteMode.CustomFlow;
    default: return WriteMode.Default;
  }
}

export function bleProfile(raw: NativeBleProfile): BleProfileInfo {
  return { serviceUuid: raw.serviceUuid ?? '', writeUuid: raw.writeUuid ?? '', notifyUuid: raw.notifyUuid,
    flowUuid: raw.flowUuid, writeWithResponse: raw.writeWithResponse === 1, writeMode: writeMode(raw.writeMode) };
}

export function device(raw: NativeDevice): DeviceRecord {
  const name = raw.name ?? null;
  switch (raw.transport) {
    case 1: {
      const manufacturers: ManufacturerData[] = [];
      if (raw.manufacturerData !== undefined) {
        manufacturers.push({ companyId: raw.manufacturerCompanyId ?? 0, data: raw.manufacturerData });
      }
      const detail: BleDetail = { kind: Transport.Ble, rssi: raw.rssi, connectable: raw.connectable,
        localName: raw.name, serviceUuids: raw.serviceUuids ?? [], manufacturerData: manufacturers };
      return { id: raw.id, name: name, detail: detail };
    }
    case 2: {
      const uuid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i;
      const services = raw.serviceUuids ?? [];
      const detail: ClassicDetail = { kind: Transport.Classic, paired: raw.paired, rssi: raw.rssi,
        sppUuids: services.filter((s: string): boolean => uuid.test(s)),
        mfiProtocols: services.filter((s: string): boolean => !uuid.test(s)) };
      return { id: raw.id, name: name, detail: detail };
    }
    case 3: {
      const detail: UsbDetail = { kind: Transport.Usb, vid: raw.vid, pid: raw.pid, serialNumber: raw.serialNumber,
        interfaceNumber: raw.interfaceNumber };
      return { id: raw.id, name: name, detail: detail };
    }
    case 4: {
      const detail: SerialDetail = { kind: Transport.Serial, path: raw.path ?? raw.id, vid: raw.vid || undefined,
        pid: raw.pid || undefined, serialNumber: raw.serialNumber };
      return { id: raw.id, name: name, detail: detail };
    }
    default: throw new InternalError('Unsupported native discovery transport ' + raw.transport);
  }
}

export function networkBinding(raw: NativeBinding): NetworkBinding {
  return { interfaceName: raw.interfaceName, interfaceIndex: raw.interfaceIndex, localIp: raw.localIp,
    networkHandle: raw.networkHandle === undefined ? undefined : BigInt(raw.networkHandle) };
}

export function networkInterface(raw: NativeNetInterface): NetInterface {
  const bind = networkBinding(raw);
  if (bind.localIp === undefined) throw new InternalError('Native interface has no IPv4 address');
  return { localIp: bind.localIp, interfaceName: bind.interfaceName, interfaceIndex: bind.interfaceIndex,
    networkHandle: bind.networkHandle, prefixLen: raw.prefixLength, kind: interfaceKinds[raw.kind] ?? NetInterfaceKind.Unknown };
}

export function networkDevice(raw: NativeNetDevice): DeviceRecord {
  const detail: NetDetail = { kind: Transport.Net, host: raw.host, port: raw.port,
    protocol: raw.protocol === 1 ? NetProtocol.Udp : NetProtocol.Tcp, bind: networkBinding(raw.bind),
    hostname: raw.hostname, serviceType: raw.serviceType, serviceInstanceName: raw.serviceInstanceName,
    rawProbeResponse: raw.rawProbeResponse ?? new Uint8Array(0), txtRecords: raw.txtRecords };
  const entry = netDevice(detail);
  return { id: entry.id, name: entry.name, detail: detail };
}

export function hidInfo(raw: NativeHidDevice): NativeHidInfo {
  return { id: raw.id, path: raw.path ?? raw.id, vid: raw.vid, pid: raw.pid, releaseNumber: raw.releaseNumber,
    usagePage: raw.usagePage, usage: raw.usage, busType: raw.busType, serialNumber: raw.serialNumber ?? null,
    manufacturer: raw.manufacturer ?? null, product: raw.product ?? null,
    maxInputReportLen: raw.maxInputReportLength, maxOutputReportLen: raw.maxOutputReportLength,
    maxFeatureReportLen: raw.maxFeatureReportLength };
}

/** Keep all caller options when applying the prepared identity returned by access. */
export function preparedEndpoint(endpoint: Endpoint, prepared: NativeEndpoint): Endpoint {
  switch (endpoint.transport) {
    case Transport.Ble: {
      const e = endpoint as BleEndpoint;
      const id = prepared.deviceId;
      if (id === undefined) throw new InternalError('Missing prepared BLE identity');
      const target: BleEndpoint = { transport: e.transport, device: e.device, deviceId: id,
        profile: e.profile, profileCandidates: e.profileCandidates, preferredMtu: e.preferredMtu, serviceUuid: e.serviceUuid,
        writeUuid: e.writeUuid, notifyUuid: e.notifyUuid, flowUuid: e.flowUuid, writeWithResponse: e.writeWithResponse,
        writeMode: e.writeMode, overrideChunkSize: e.overrideChunkSize, ringCapacity: e.ringCapacity,
        connectTimeoutMs: e.connectTimeoutMs, interChunkDelayMs: e.interChunkDelayMs,
        ivtFallbackOnCreditTimeout: e.ivtFallbackOnCreditTimeout, serviceSelectionOrder: e.serviceSelectionOrder,
        writeStallTimeoutMs: e.writeStallTimeoutMs, acceptAllDevices: e.acceptAllDevices,
        optionalServices: e.optionalServices, customFlow: e.customFlow };
      return target;
    }
    case Transport.Classic: {
      const e = endpoint as ClassicEndpoint;
      const id = prepared.deviceId;
      if (id === undefined) throw new InternalError('Missing paired Classic identity');
      const target: ClassicEndpoint = { transport: e.transport, deviceId: id, mfiProtocol: prepared.mfiProtocol,
        sppUuid: e.sppUuid, secure: e.secure, rfcommChannel: e.rfcommChannel, ringCapacity: e.ringCapacity,
        readBufferCapacity: e.readBufferCapacity, overflowPolicy: e.overflowPolicy, connectTimeoutMs: e.connectTimeoutMs };
      return target;
    }
    case Transport.Usb: {
      const e = endpoint as UsbEndpoint;
      const target: UsbEndpoint = { transport: e.transport, device: e.device, deviceId: prepared.deviceId,
        vid: e.vid, pid: e.pid, serialNumber: e.serialNumber, interfaceNumber: e.interfaceNumber, filters: e.filters,
        inEndpoint: e.inEndpoint, outEndpoint: e.outEndpoint, configurationValue: e.configurationValue,
        alternateSetting: e.alternateSetting, detachKernelDriver: e.detachKernelDriver, backend: e.backend,
        androidFd: e.androidFd, ringCapacity: e.ringCapacity, openTimeoutMs: e.openTimeoutMs,
        zeroLengthInPolicy: e.zeroLengthInPolicy, pullMode: e.pullMode };
      return target;
    }
    case Transport.Serial: {
      const e = endpoint as SerialEndpoint;
      const path = prepared.path;
      if (path === undefined) throw new InternalError('Missing prepared serial path');
      const target: SerialEndpoint = { transport: e.transport, path: path, baudRate: e.baudRate,
        dataBits: e.dataBits, parity: e.parity, stopBits: e.stopBits, flowControl: e.flowControl,
        port: e.port, androidFd: e.androidFd, ringCapacity: e.ringCapacity, vid: e.vid, pid: e.pid };
      return target;
    }
    default: return endpoint;
  }
}
