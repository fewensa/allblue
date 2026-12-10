import { AbortSignal } from './Cancellation';
import { BleProfile, Transport, WriteMode } from './Wire';
import { ALLBlueDevice } from './Device';
import { NetDiscoveryOptions, TcpEndpoint, UdpEndpoint, UdpListenEndpoint } from './NetTypes';

export interface SignalOptions { signal?: AbortSignal }
export interface AccessOptions extends SignalOptions { interactive?: boolean }
export interface ClassicDiscoveryOptions { includeCached?: boolean }
export interface DeviceOptions extends AccessOptions {
  transport?: Transport;
  classic?: ClassicDiscoveryOptions;
  net?: NetDiscoveryOptions;
  filter?: (device: ALLBlueDevice) => boolean;
  queueCapacity?: number;
}
export interface OpenRetry { maxAttempts: number; delayMs: number; timeoutMs: number }
export interface OpenOptions extends AccessOptions { retry?: OpenRetry }
export interface ReadOptions extends SignalOptions { timeoutMs?: number }
export interface GattReadOptions extends ReadOptions { serviceUuid?: string }
export interface WriteReportOptions {
  mode?: WriteMode;
  characteristicUuid?: string;
  withResponse?: boolean;
  onSubmitted?: () => void;
}
export interface WriteOptions extends SignalOptions {
  mode?: WriteMode;
  characteristicUuid?: string;
  withResponse?: boolean;
}
export interface WatchOptions extends SignalOptions { queueCapacity?: number }
export interface FlowDecision { creditDelta?: number; newMtu?: number }
export interface CustomFlowConfig {
  initialCredits: number;
  initialMtu?: number;
  parsePacket(packet: Uint8Array): FlowDecision;
}
export enum BleServiceSelectionOrder {
  Auto = 'auto',
  DeclarationOrder = 'declarationOrder',
}
export enum ZeroLengthInPolicy {
  Ignore = 'ignore',
  EmitEmptyPacket = 'emitEmptyPacket',
  CloseStream = 'closeStream',
}
export enum OverflowPolicy {
  Default = 'default',
  Block = 'block',
  DropOldest = 'dropOldest',
  DropNewest = 'dropNewest',
}
export enum BleUuidMatchKind {
  Exact = 'exact',
  Prefix = 'prefix',
  Pattern = 'pattern',
}

export class BleUuidMatch {
  kind: BleUuidMatchKind;
  value: string;
  constructor(kind: BleUuidMatchKind, value: string) {
    this.kind = kind;
    this.value = value;
  }
  static exact(value: string): BleUuidMatch { return new BleUuidMatch(BleUuidMatchKind.Exact, value); }
  static prefix(value: string): BleUuidMatch { return new BleUuidMatch(BleUuidMatchKind.Prefix, value); }
  static pattern(value: string): BleUuidMatch { return new BleUuidMatch(BleUuidMatchKind.Pattern, value); }
}

export interface BleProfileCandidate {
  service: BleUuidMatch;
  write: BleUuidMatch;
  notify?: BleUuidMatch;
  flow?: BleUuidMatch;
}
export interface BleProfileInfo {
  readonly serviceUuid: string;
  readonly writeUuid: string;
  readonly notifyUuid?: string;
  readonly flowUuid?: string;
  readonly writeWithResponse: boolean;
  readonly writeMode: WriteMode;
}
export interface BleMtu {
  readonly attMtu?: number;
  readonly maxWritePayload?: number;
  readonly peerLimit?: number;
  readonly effectivePayload: number;
}

export interface BleEndpoint {
  transport: Transport;
  device?: Object;
  deviceId?: string;
  serviceSelectionOrder?: BleServiceSelectionOrder;
  preferredMtu?: number;
  profileCandidates?: readonly BleProfileCandidate[];
  interChunkDelayMs?: number;
  ivtFallbackOnCreditTimeout?: boolean;
  writeStallTimeoutMs?: number;
  acceptAllDevices?: boolean;
  optionalServices?: readonly string[];
  profile?: BleProfile;
  serviceUuid?: string;
  writeUuid?: string;
  notifyUuid?: string;
  flowUuid?: string;
  writeWithResponse?: boolean;
  writeMode?: WriteMode;
  overrideChunkSize?: number;
  connectTimeoutMs?: number;
  customFlow?: CustomFlowConfig;
  ringCapacity?: number;
}
export interface ClassicEndpoint {
  transport: Transport;
  deviceId: string;
  overflowPolicy?: OverflowPolicy;
  readBufferCapacity?: number;
  rfcommChannel?: number;
  sppUuid?: string;
  mfiProtocol?: string;
  secure?: boolean;
  connectTimeoutMs?: number;
  ringCapacity?: number;
}
export interface UsbFilter {
  vendorId?: number;
  productId?: number;
  serialNumber?: string;
  classCode?: number;
  subclassCode?: number;
  protocolCode?: number;
}
export interface UsbEndpoint {
  transport: Transport;
  vid?: number;
  pid?: number;
  filters?: UsbFilter[];
  zeroLengthInPolicy?: ZeroLengthInPolicy;
  pullMode?: boolean;
  device?: Object;
  deviceId?: string;
  configurationValue?: number;
  alternateSetting?: number;
  detachKernelDriver?: boolean;
  serialNumber?: string;
  interfaceNumber?: number;
  inEndpoint?: number;
  outEndpoint?: number;
  backend?: UsbBackend;
  androidFd?: number;
  openTimeoutMs?: number;
  ringCapacity?: number;
}
export interface SerialEndpoint {
  transport: Transport;
  port?: Object;
  path?: string;
  baudRate?: number;
  dataBits?: SerialDataBits;
  parity?: SerialParity;
  stopBits?: SerialStopBits;
  flowControl?: SerialFlowControl;
  androidFd?: number;
  vid?: number;
  pid?: number;
  ringCapacity?: number;
}
export type NetEndpoint = TcpEndpoint | UdpEndpoint | UdpListenEndpoint;
export type Endpoint = BleEndpoint | ClassicEndpoint | UsbEndpoint | SerialEndpoint | NetEndpoint;

export enum UsbBackend {
  Auto = 'auto',
  Usbprint = 'usbprint',
  Winusb = 'winusb',
  Libusb = 'libusb',
}

export enum SerialParity {
  None = 'none',
  Odd = 'odd',
  Even = 'even',
}

export enum SerialFlowControl {
  None = 'none',
  RtsCts = 'rts-cts',
  XonXoff = 'xon-xoff',
}

export enum SerialDataBits { Five = 5, Six = 6, Seven = 7, Eight = 8 }
export enum SerialStopBits { One = 1, Two = 2 }
