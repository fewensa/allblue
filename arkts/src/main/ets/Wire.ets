export enum Transport {
  All = 'all',
  Ble = 'ble',
  Classic = 'classic',
  Usb = 'usb',
  Serial = 'serial',
  Net = 'net',
}
export type ConcreteTransport = Transport;
export enum ConnectionState {
  Connecting = 'connecting',
  Connected = 'connected',
  Disconnecting = 'disconnecting',
  Disconnected = 'disconnected',
}
export enum DisconnectKind {
  LocalClose = 'localClose',
  DeviceRemoved = 'deviceRemoved',
  BluetoothLinkLost = 'bluetoothLinkLost',
  NetworkLost = 'networkLost',
  PeerClosed = 'peerClosed',
  TransportError = 'transportError',
  Unknown = 'unknown',
}
export enum WriteMode {
  Default = 'default',
  SinglePacket = 'single-packet',
  Chunked = 'chunked',
  IvtFf03 = 'ivt-ff03',
  CustomFlow = 'custom-flow',
}
export enum BleProfile {
  Auto = 'auto',
  IvtFf00 = 'ivt-ff00',
  FscUart = 'fsc-uart',
  Custom = 'custom',
}
export enum HidBusType {
  Unknown = 'unknown',
  Usb = 'usb',
  Bluetooth = 'bluetooth',
  BleHogp = 'ble-hogp',
}
export enum AccessStatus {
  Ready = 'ready',
  PermissionNeeded = 'permissionNeeded',
  SelectionNeeded = 'selectionNeeded',
  PairingNeeded = 'pairingNeeded',
  PoweredOff = 'poweredOff',
  Denied = 'denied',
  Unsupported = 'unsupported',
  RequiresOperation = 'requiresOperation',
  Unknown = 'unknown',
  Cancelled = 'cancelled',
  Timeout = 'timeout',
  MissingConfiguration = 'missingConfiguration',
  Unavailable = 'unavailable',
}
export enum AccessOperation {
  Discover = 'discover',
  Open = 'open',
  Select = 'select',
  Pair = 'pair',
  LocalNetwork = 'localNetwork',
}
export enum WriteOutcome {
  Success = 'success',
  Failure = 'failure',
  Cancelled = 'cancelled',
}
export enum WriteConfirmation {
  DriverAccepted = 'driverAccepted',
  OsAccepted = 'osAccepted',
  PeerAcknowledged = 'peerAcknowledged',
}
export enum BleAdapterState {
  On = 'on',
  Off = 'off',
  Unauthorized = 'unauthorized',
  Unsupported = 'unsupported',
  Unknown = 'unknown',
}
export enum WifiSecurity {
  Open = 'open',
  Wpa2Personal = 'wpa2Personal',
  Wpa3Personal = 'wpa3Personal',
  Unsupported = 'unsupported',
}

export class ErrorCode {
  static readonly OK: number = 0;
  static readonly INVALID_ARG: number = -1;
  static readonly NOT_FOUND: number = -2;
  static readonly PERMISSION: number = -3;
  static readonly TIMEOUT: number = -4;
  static readonly DISCONNECTED: number = -5;
  static readonly PACKET_TOO_BIG: number = -6;
  static readonly UNSUPPORTED: number = -7;
  static readonly BUSY: number = -8;
  static readonly IO: number = -9;
  static readonly INTERNAL: number = -10;
  static readonly CANCELLED: number = -11;
}

export enum TransportCode { All = 0, Ble = 1, Classic = 2, Usb = 3, Serial = 4, Net = 5 }
export enum WriteModeCode { Default = 0, SinglePacket = 1, Chunked = 2, IvtFf03 = 3, CustomFlow = 1000 }
export enum BleProfileCode { Auto = 0, IvtFf00 = 1, FscUart = 2, Custom = 1000 }

const transportNames: Transport[] = [Transport.All, Transport.Ble, Transport.Classic, Transport.Usb, Transport.Serial, Transport.Net];
const states: ConnectionState[] = [ConnectionState.Connecting, ConnectionState.Connected, ConnectionState.Disconnecting, ConnectionState.Disconnected];
const disconnectKinds: (DisconnectKind | undefined)[] = [
  undefined, DisconnectKind.LocalClose, DisconnectKind.DeviceRemoved, DisconnectKind.BluetoothLinkLost, DisconnectKind.NetworkLost,
  DisconnectKind.PeerClosed, DisconnectKind.TransportError, DisconnectKind.Unknown,
];
const hidBuses: HidBusType[] = [HidBusType.Unknown, HidBusType.Usb, HidBusType.Bluetooth, HidBusType.BleHogp];
const accessStatuses: AccessStatus[] = [
  AccessStatus.Ready, AccessStatus.PermissionNeeded, AccessStatus.SelectionNeeded, AccessStatus.PairingNeeded, AccessStatus.PoweredOff, AccessStatus.Denied, AccessStatus.Unsupported,
  AccessStatus.RequiresOperation, AccessStatus.Unknown, AccessStatus.Cancelled, AccessStatus.Timeout, AccessStatus.MissingConfiguration, AccessStatus.Unavailable,
];
const outcomes: WriteOutcome[] = [WriteOutcome.Success, WriteOutcome.Failure, WriteOutcome.Cancelled];
const confirmations: WriteConfirmation[] = [WriteConfirmation.DriverAccepted, WriteConfirmation.OsAccepted, WriteConfirmation.PeerAcknowledged];

export function transportCode(value: Transport): TransportCode {
  switch (value) {
    case Transport.All: return TransportCode.All;
    case Transport.Ble: return TransportCode.Ble;
    case Transport.Classic: return TransportCode.Classic;
    case Transport.Usb: return TransportCode.Usb;
    case Transport.Serial: return TransportCode.Serial;
    case Transport.Net: return TransportCode.Net;
  }
}
export function transportFromCode(code: number): ConcreteTransport | undefined {
  const value = transportNames[code];
  return value === Transport.All ? undefined : value;
}
export function transportsFromMask(mask: number): Set<ConcreteTransport> {
  const result = new Set<ConcreteTransport>();
  for (let code = TransportCode.Ble; code <= TransportCode.Net; code++) {
    const value = transportFromCode(code);
    if (value !== undefined && (mask & (1 << code)) !== 0) result.add(value);
  }
  return result;
}
export function writeModeCode(value: WriteMode): WriteModeCode {
  switch (value) {
    case WriteMode.Default: return WriteModeCode.Default;
    case WriteMode.SinglePacket: return WriteModeCode.SinglePacket;
    case WriteMode.Chunked: return WriteModeCode.Chunked;
    case WriteMode.IvtFf03: return WriteModeCode.IvtFf03;
    case WriteMode.CustomFlow: return WriteModeCode.CustomFlow;
  }
}
export function bleProfileCode(value: BleProfile): BleProfileCode {
  switch (value) {
    case BleProfile.Auto: return BleProfileCode.Auto;
    case BleProfile.IvtFf00: return BleProfileCode.IvtFf00;
    case BleProfile.FscUart: return BleProfileCode.FscUart;
    case BleProfile.Custom: return BleProfileCode.Custom;
  }
}
export function connectionStateFromCode(code: number): ConnectionState { return states[code] ?? ConnectionState.Disconnected; }
export function disconnectKindFromCode(code: number): DisconnectKind | undefined {
  return code === 0 ? undefined : disconnectKinds[code] ?? DisconnectKind.Unknown;
}
export function hidBusFromCode(code: number): HidBusType { return hidBuses[code] ?? HidBusType.Unknown; }
export function accessStatusFromCode(code: number): AccessStatus { return accessStatuses[code] ?? AccessStatus.Unknown; }
export function writeOutcomeFromCode(code: number): WriteOutcome { return outcomes[code] ?? WriteOutcome.Failure; }
export function writeConfirmationFromCode(code: number): WriteConfirmation {
  return confirmations[code] ?? WriteConfirmation.DriverAccepted;
}
