import { util } from '@kit.ArkTS';
import { BridgeError, BridgeStatus } from './BridgeStatus';

export enum HostOperation {
  Probe = 1, Access = 2, Close = 3, Cancel = 4, ScanNext = 5,
  BleState = 16, BleList = 17, BleScan = 18, BleConnect = 19, BleServices = 20,
  BleMtu = 21, BleSubscribe = 22, BleNotifyNext = 23, BleRead = 24, BleWrite = 25, BleRssi = 26,
  ClassicList = 32, ClassicScan = 33, ClassicPair = 34, ClassicConnect = 35, ClassicRead = 36, ClassicWrite = 37,
  UsbList = 48, UsbRight = 49, UsbConnect = 50, UsbClaim = 51, UsbRelease = 52,
  UsbControl = 53, UsbBulk = 54, UsbInterrupt = 55, UsbSetConfiguration = 56,
  SerialList = 64, SerialOpen = 65, SerialRead = 66, SerialWrite = 67, SerialControl = 68,
  NetBindProcess = 80, NetWifiInfo = 81, NetUnbindProcess = 82
}

export interface HostRequest {
  operation: HostOperation;
  timeoutMs: number;
  handle: number;
  flags: number;
  arg0: number;
  arg1: number;
  arg2: number;
  arg3: number;
  text: string;
  data: Uint8Array;
  readLimit: number;
  uuid: Uint8Array;
}

export interface HostReply {
  status: BridgeStatus;
  value: number;
  data?: Uint8Array;
  uuid?: Uint8Array;
  message?: string;
}

export type HostComplete = (reply: HostReply) => boolean;
export type HostDispatch = (request: HostRequest, complete: HostComplete) => void;

export function reply(value: number = 0, data?: Uint8Array, uuid?: Uint8Array): HostReply {
  return { status: BridgeStatus.Ok, value: value, data: data, uuid: uuid };
}

export function jsonReply(text: string): HostReply {
  return reply(0, new util.TextEncoder().encodeInto(text));
}

export function uuidText(bytes: Uint8Array): string {
  if (bytes.length !== 16) throw new BridgeError(BridgeStatus.InvalidArgument, 'Expected a 16-byte UUID');
  let value = '';
  for (let i = 0; i < bytes.length; i++) {
    if (i === 4 || i === 6 || i === 8 || i === 10) value += '-';
    value += bytes[i].toString(16).padStart(2, '0');
  }
  return value;
}

export function uuidBytes(text: string): Uint8Array {
  const value = text.toLowerCase().replace(/-/g, '');
  if (!/^[0-9a-f]{32}$/.test(value)) throw new BridgeError(BridgeStatus.Io, 'Invalid UUID received from Bluetooth');
  const bytes = new Uint8Array(16);
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(value.substring(i * 2, i * 2 + 2), 16);
  return bytes;
}
