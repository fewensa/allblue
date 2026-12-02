import { DisconnectedError, IoError, NotFoundError, PermissionError, TimeoutError,
  UnsupportedError } from "@allbluex/core";

export interface RawDevice {
  deviceId: string;
  name?: string;
  localName?: string;
  RSSI?: number;
  connectable?: boolean;
  advertisServiceUUIDs?: string[];
  advertisData?: ArrayBuffer;
}
export interface Characteristic {
  uuid: string;
  properties: { write?: boolean; writeWithoutResponse?: boolean; writeNoResponse?: boolean;
    read?: boolean; notify?: boolean; indicate?: boolean };
}
type Device = { deviceId: string };
export type Address = Device & { serviceId: string; characteristicId: string };
export type ValueEvent = Address & { value: ArrayBuffer };
type Results = {
  getConnectedBluetoothDevices: { devices: RawDevice[] };
  getBluetoothDevices: { devices: RawDevice[] };
  getBLEDeviceServices: { services: { uuid: string }[] };
  getBLEDeviceCharacteristics: { characteristics: Characteristic[] };
  setBLEMTU: { mtu?: number };
};
type Params = {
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
  writeBLECharacteristicValue: Address & { value: ArrayBuffer; writeType: "write" | "writeNoResponse" };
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
export interface MiniAppBleApi extends Calls {
  getDeviceInfo?(): { platform?: string };
  getSystemInfoSync?(): { platform?: string };
  onBluetoothDeviceFound?(listener: (event: { devices: RawDevice[] }) => void): void;
  offBluetoothDeviceFound?(listener: (event: { devices: RawDevice[] }) => void): void;
  onBLECharacteristicValueChange?(listener: (event: ValueEvent) => void): void;
  offBLECharacteristicValueChange?(listener: (event: ValueEvent) => void): void;
  onBLEConnectionStateChange?(listener: (event: Device & { connected: boolean }) => void): void;
  offBLEConnectionStateChange?(listener: (event: Device & { connected: boolean }) => void): void;
  onBLEMTUChange?(listener: (event: Device & { mtu: number }) => void): void;
  offBLEMTUChange?(listener: (event: Device & { mtu: number }) => void): void;
}
export interface MiniAppConfig {
  api?: MiniAppBleApi;
  platform?: "android" | "ios" | "ohos" | "devtools" | "unknown";
  preferredMtu?: number;
  allowUnnamedDevices?: boolean;
}
export function host(config: MiniAppConfig): MiniAppBleApi {
  const globals = globalThis as { wx?: MiniAppBleApi; uni?: MiniAppBleApi; Taro?: MiniAppBleApi };
  const api = config.api ?? globals.wx ?? globals.uni ?? globals.Taro;
  if (!api) throw new UnsupportedError("No mini-program BLE host available");
  return api;
}

const adapters = new WeakMap<MiniAppBleApi, Promise<unknown>>();
function hostError(error: unknown, api: MiniAppBleApi) {
  const info = error as { errCode?: number; errno?: number; errMsg?: string; message?: string } | null;
  const message = info?.errMsg ?? info?.message ?? String(error);
  switch (Number(info?.errCode ?? info?.errno)) {
    case 10000: adapters.delete(api); return new IoError(message);
    case 10001: adapters.delete(api); return new PermissionError(message);
    case 10003: return new IoError(message);
    case 10012: return new TimeoutError(message);
    case 10004: case 10005: return new NotFoundError(message);
    case 10006: return new DisconnectedError(message);
    default: return new IoError(message);
  }
}
export function call<K extends Method>(api: MiniAppBleApi, key: K, options: Params[K]): Promise<Result<K>> {
  return new Promise((resolve, reject) => {
    const method = api[key] as ((o: Options<K>) => unknown) | undefined;
    if (!method) throw new UnsupportedError(`BLE host does not implement ${key}`);
    let settled = false;
    function fail(error: unknown) {
      if (settled) return;
      settled = true;
      reject(hostError(error, api));
    }
    function success(value: Result<K>) {
      if (value?.errMsg && !/\bok\b/i.test(value.errMsg)) return fail(value);
      if (settled) return;
      settled = true;
      resolve(value);
    }
    try {
      const result = method.call(api, { ...options, success, fail }) as PromiseLike<Result<K>> | undefined;
      if (result && typeof result.then === "function") result.then(success, fail);
    } catch (error) { fail(error); }
  });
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
