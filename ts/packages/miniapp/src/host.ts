import { ALLBlueError, CancelledError, DisconnectedError, IoError, NotFoundError, PermissionError, TimeoutError,
  UnsupportedError } from "@allbluex/core";

import { connectFailure } from "./connect-errors.js";
import { invoke } from "./host-call.js";
import type { MiniAppHostApi, MiniAppNetApi, MiniAppWifiApi } from "./net-host.js";

export interface RawDevice {
  deviceId: string;
  name?: string;
  localName?: string;
  RSSI?: number;
  connectable?: boolean;
  advertisServiceUUIDs?: string[];
  advertisData?: ArrayBuffer;
  manufacturerData?: ReadonlyArray<{ companyId: number; data: ArrayBuffer }>;
  serviceData?: Record<string, ArrayBuffer>;
  txPowerLevel?: number;
  address?: string;
}
export interface Characteristic {
  uuid: string;
  properties: { write?: boolean; writeWithoutResponse?: boolean; writeNoResponse?: boolean;
    read?: boolean; notify?: boolean; indicate?: boolean };
}
type Device = { deviceId: string };
export type Address = Device & { serviceId: string; characteristicId: string };
export type ValueEvent = Address & { value: ArrayBuffer };
export type AdapterAvailability = { available?: boolean; discovering?: boolean };
type Results = {
  getSetting: { authSetting?: Record<string, boolean> };
  getBluetoothAdapterState: AdapterAvailability;
  getConnectedBluetoothDevices: { devices: RawDevice[] };
  getBluetoothDevices: { devices: RawDevice[] };
  getBLEDeviceServices: { services: { uuid: string }[] };
  getBLEDeviceCharacteristics: { characteristics: Characteristic[] };
  setBLEMTU: { mtu?: number };
};
type Params = {
  getSetting: object;
  authorize: { scope: "scope.bluetooth" };
  getBluetoothAdapterState: object;
  openBluetoothAdapter: object;
  startBluetoothDevicesDiscovery: { allowDuplicatesKey: boolean; interval: number; services: string[] };
  stopBluetoothDevicesDiscovery: object;
  getConnectedBluetoothDevices: { services: string[] };
  getBluetoothDevices: object;
  createBLEConnection: Device & { timeout: number };
  closeBLEConnection: Device;
  getBLEDeviceServices: Device;
  getBLEDeviceCharacteristics: Device & { serviceId: string };
  notifyBLECharacteristicValueChange: Address & { state: boolean };
  writeBLECharacteristicValue: Address & { value: ArrayBuffer; writeType?: "write" | "writeNoResponse" };
  readBLECharacteristicValue: Address;
  setBLEMTU: Device & { mtu: number };
};
type Method = keyof Params;
type Result<K> = (K extends keyof Results ? Results[K] : object) & { errMsg?: string };
type Options<K extends Method> = Params[K] & {
  success: (value: Result<K>) => void;
  fail: (error: unknown) => void;
};
type Calls = { [K in Method]?: (options: Options<K>) => unknown };
export interface MiniAppBleApi extends Calls, MiniAppHostApi {
  getPerformance?(): { now(): number };
  getAppAuthorizeSetting?(): { bluetoothAuthorized?: string };
  getSystemSetting?(): { bluetoothEnabled?: boolean };
  onBluetoothAdapterStateChange?(listener: (event: AdapterAvailability) => void): void;
  offBluetoothAdapterStateChange?(listener: (event: AdapterAvailability) => void): void;
  onBluetoothDeviceFound?(listener: (event: { devices: RawDevice[] }) => void): void;
  offBluetoothDeviceFound?(listener: (event: { devices: RawDevice[] }) => void): void;
  onBLECharacteristicValueChange?(listener: (event: ValueEvent) => void): void;
  offBLECharacteristicValueChange?(listener: (event: ValueEvent) => void): void;
  onBLEConnectionStateChange?(listener: (event: Device & { connected: boolean }) => void): void;
  offBLEConnectionStateChange?(listener: (event: Device & { connected: boolean }) => void): void;
  onBLEMTUChange?(listener: (event: Device & { mtu: number }) => void): void;
  offBLEMTUChange?(listener: (event: Device & { mtu: number }) => void): void;
}
export type MiniAppApi = MiniAppBleApi & MiniAppNetApi & MiniAppWifiApi;
export interface MiniAppConfig {
  api?: MiniAppApi;
  platform?: "android" | "ios" | "ohos" | "devtools" | "unknown";
  preferredMtu?: number;
  allowUnnamedDevices?: boolean;
}
export function host(config: MiniAppConfig): MiniAppApi {
  const globals = globalThis as { wx?: MiniAppApi; uni?: MiniAppApi; Taro?: MiniAppApi };
  const api = config.api ?? globals.wx ?? globals.uni ?? globals.Taro;
  if (!api) throw new UnsupportedError("No mini-program host available");
  return api;
}

const adapters = new WeakMap<MiniAppBleApi, Promise<unknown>>();
// Code 10001 reports adapter unavailability. Some hosts expose the specific
// radio or authorization state through a separate settings API.
export class AdapterUnavailableError extends PermissionError {}

function hostError(error: unknown, api: MiniAppBleApi, method: Method) {
  if (error instanceof ALLBlueError) return error;
  const info = error as { errCode?: number; errno?: number; errMsg?: string; message?: string } | null;
  const message = info?.errMsg ?? info?.message ?? String(error);
  if (/auth(?:orize)?[ :_-]*(?:deny|denied)|permission denied/i.test(message)) return new PermissionError(message);
  if (/fail cancel(?:led)?$/i.test(message)) return new CancelledError(message);
  switch (Number(info?.errCode ?? info?.errno)) {
    case 10000: adapters.delete(api); return new IoError(message);
    case 10001:
      adapters.delete(api);
      return method === "getBluetoothAdapterState" ? new AdapterUnavailableError(message) : new PermissionError(message);
    case 10003: return method === "createBLEConnection" ? connectFailure(new IoError(message)) : new IoError(message);
    case 10012: return method === "createBLEConnection" ? connectFailure(new TimeoutError(message)) : new TimeoutError(message);
    case 10004: case 10005: return new NotFoundError(message);
    case 10006: return new DisconnectedError(message);
    default: return new IoError(message);
  }
}
export function call<K extends Method>(api: MiniAppBleApi, key: K, options: Params[K]): Promise<Result<K>> {
  const method = api[key] as ((o: Options<K>) => unknown) | undefined;
  if (!method) return Promise.reject(new UnsupportedError(`BLE host does not implement ${key}`));
  return invoke<Result<K>>((success, fail) => method.call(api, { ...options, success, fail }),
    error => hostError(error, api, key));
}
export function adapter(api: MiniAppBleApi) {
  let opening = adapters.get(api);
  if (!opening) {
    opening = call(api, "openBluetoothAdapter", {}).catch(error => {
      if (/already open/i.test(error.message)) return;
      adapters.delete(api);
      throw error;
    });
    adapters.set(api, opening);
  }
  return opening;
}
