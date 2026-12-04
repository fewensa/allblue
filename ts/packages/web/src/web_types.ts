import { CancelledError, abortError } from "@allbluex/core";
import {
  ALLBlueError,
  BusyError,
  DisconnectedError,
  InvalidArgumentError,
  IoError,
  NotFoundError,
  PacketTooBigError,
  PermissionError,
  TimeoutError,
  UnsupportedError,
} from "@allbluex/core";

export interface WebBluetoothCharacteristicProperties {
  readonly read?: boolean;
  readonly write?: boolean;
  readonly writeWithoutResponse?: boolean;
  readonly notify?: boolean;
  readonly indicate?: boolean;
}

export interface WebBluetoothCharacteristic {
  readonly uuid: string;
  readonly value?: DataView | null;
  readonly properties?: WebBluetoothCharacteristicProperties;
  readValue?(): Promise<DataView>;
  startNotifications(): Promise<WebBluetoothCharacteristic>;
  stopNotifications(): Promise<WebBluetoothCharacteristic>;
  writeValueWithResponse?(value: BufferSource): Promise<void>;
  writeValueWithoutResponse?(value: BufferSource): Promise<void>;
  writeValue?(value: BufferSource): Promise<void>;
  addEventListener(type: string, listener: (event: Event) => void): void;
  removeEventListener(type: string, listener: (event: Event) => void): void;
}

export interface WebBluetoothService {
  readonly uuid: string;
  getCharacteristic(uuid: string | number): Promise<WebBluetoothCharacteristic>;
  getCharacteristics?(): Promise<WebBluetoothCharacteristic[]>;
}

export interface WebBluetoothGattServer {
  readonly connected: boolean;
  connect(): Promise<WebBluetoothGattServer>;
  disconnect(): void;
  getPrimaryService(uuid: string | number): Promise<WebBluetoothService>;
  getPrimaryServices?(): Promise<WebBluetoothService[]>;
}

export interface WebAdvertisement extends Event {
  readonly name?: string;
  readonly rssi?: number;
  readonly txPower?: number;
  readonly uuids?: readonly string[];
  readonly manufacturerData?: ReadonlyMap<number, DataView>;
  readonly serviceData?: ReadonlyMap<string, DataView>;
}

export interface WebBluetoothDevice {
  watchAdvertisements?(options: { signal: AbortSignal }): Promise<void>;
  readonly id: string;
  readonly name?: string | null;
  readonly gatt?: WebBluetoothGattServer;
  addEventListener(type: string, listener: (event: Event) => void): void;
  removeEventListener(type: string, listener: (event: Event) => void): void;
}

export interface WebBluetoothRequestOptions {
  filters?: Array<{ services?: Array<string | number>; name?: string; namePrefix?: string }>;
  optionalServices?: Array<string | number>;
  acceptAllDevices?: boolean;
}

export interface WebBluetoothApi {
  requestDevice(options: WebBluetoothRequestOptions): Promise<WebBluetoothDevice>;
  getDevices?(): Promise<WebBluetoothDevice[]>;
}

export interface WebUsbEndpoint {
  readonly endpointNumber: number;
  readonly direction: "in" | "out";
  readonly type: "bulk" | "interrupt" | "isochronous";
  readonly packetSize: number;
}

export interface WebUsbAlternateInterface {
  readonly alternateSetting: number;
  readonly interfaceClass: number;
  readonly interfaceSubclass: number;
  readonly interfaceProtocol: number;
  readonly endpoints: readonly WebUsbEndpoint[];
}

export interface WebUsbInterface {
  readonly interfaceNumber: number;
  readonly alternate: WebUsbAlternateInterface;
  readonly alternates: readonly WebUsbAlternateInterface[];
}

export interface WebUsbConfiguration {
  readonly configurationValue: number;
  readonly interfaces: readonly WebUsbInterface[];
}

export interface WebUsbTransferInResult {
  readonly data?: DataView;
  readonly status: "ok" | "stall" | "babble";
}

export interface WebUsbTransferOutResult {
  readonly bytesWritten: number;
  readonly status: "ok" | "stall" | "babble";
}

export interface WebUsbDevice {
  readonly vendorId: number;
  readonly productId: number;
  readonly productName?: string | null;
  readonly serialNumber?: string | null;
  readonly opened: boolean;
  readonly configuration?: WebUsbConfiguration | null;
  readonly configurations?: readonly WebUsbConfiguration[];
  open(): Promise<void>;
  close(): Promise<void>;
  selectConfiguration(configurationValue: number): Promise<void>;
  claimInterface(interfaceNumber: number): Promise<void>;
  releaseInterface(interfaceNumber: number): Promise<void>;
  selectAlternateInterface?(interfaceNumber: number, alternateSetting: number): Promise<void>;
  clearHalt?(direction: "in" | "out", endpointNumber: number): Promise<void>;
  transferIn(endpointNumber: number, length: number): Promise<WebUsbTransferInResult>;
  transferOut(endpointNumber: number, data: BufferSource): Promise<WebUsbTransferOutResult>;
}

export interface WebUsbConnectionEvent extends Event {
  readonly device: WebUsbDevice;
}

export interface WebUsbApi {
  getDevices(): Promise<WebUsbDevice[]>;
  requestDevice(options: { filters: Array<{ vendorId?: number; productId?: number; serialNumber?: string }> }): Promise<WebUsbDevice>;
  addEventListener?(type: string, listener: (event: WebUsbConnectionEvent) => void): void;
  removeEventListener?(type: string, listener: (event: WebUsbConnectionEvent) => void): void;
}

export interface WebSerialPortInfo {
  readonly usbVendorId?: number;
  readonly usbProductId?: number;
}

export interface WebSerialOpenOptions {
  baudRate: number;
  dataBits?: number;
  stopBits?: number;
  parity?: "none" | "even" | "odd";
  flowControl?: "none" | "hardware";
}

export interface WebSerialPort {
  readonly readable: ReadableStream<Uint8Array> | null;
  readonly writable: WritableStream<Uint8Array> | null;
  getInfo(): WebSerialPortInfo;
  open(options: WebSerialOpenOptions): Promise<void>;
  close(): Promise<void>;
}

export interface WebSerialApi {
  getPorts(): Promise<WebSerialPort[]>;
  requestPort(options?: { filters?: Array<{ usbVendorId?: number; usbProductId?: number }> }): Promise<WebSerialPort>;
  addEventListener?(type: string, listener: (event: Event) => void): void;
  removeEventListener?(type: string, listener: (event: Event) => void): void;
}

export interface WebNavigatorLike {
  readonly bluetooth?: WebBluetoothApi;
  readonly usb?: WebUsbApi;
  readonly serial?: WebSerialApi;
}

export function supportsConnectionEvents<T extends WebUsbApi | WebSerialApi>(
  api: T | undefined,
): api is T & Required<Pick<T, "addEventListener" | "removeEventListener">> {
  return typeof api?.addEventListener === "function" && typeof api?.removeEventListener === "function";
}

export function getWebNavigator(): WebNavigatorLike {
  return (globalThis.navigator ?? {}) as unknown as WebNavigatorLike;
}

export function normalizeUuid(uuid: string): string {
  const clean = uuid.trim().toLowerCase();
  if (/^[0-9a-f]{4}$/.test(clean)) {
    return `0000${clean}-0000-1000-8000-00805f9b34fb`;
  }
  if (/^0x[0-9a-f]{4}$/.test(clean)) {
    return `0000${clean.slice(2)}-0000-1000-8000-00805f9b34fb`;
  }
  return clean;
}

export function copyBuffer(view: DataView): Uint8Array {
  const out = new Uint8Array(view.byteLength);
  out.set(new Uint8Array(view.buffer, view.byteOffset, view.byteLength));
  return out;
}

export function toArrayBuffer(data: Uint8Array): ArrayBuffer {
  const out = new Uint8Array(data.byteLength);
  out.set(data);
  return out.buffer;
}

export function mapWebError(error: unknown, fallbackMessage: string): Error {
  if (error instanceof ALLBlueError) {
    return error;
  }
  if (error instanceof Error) {
    switch (error.name) {
      case "AbortError":
        return new CancelledError(error.message || fallbackMessage);
      case "NotFoundError":
        return new NotFoundError(error.message || fallbackMessage);
      case "NotAllowedError":
      case "SecurityError":
        return new PermissionError(error.message || fallbackMessage);
      case "NetworkError":
        return new DisconnectedError(error.message || fallbackMessage);
      case "NotSupportedError":
        return new UnsupportedError(error.message || fallbackMessage);
      case "InvalidStateError":
      case "BusyError":
        return new BusyError(error.message || fallbackMessage);
      case "TimeoutError":
        return new TimeoutError(error.message || fallbackMessage);
      case "TypeError":
      case "RangeError":
      case "SyntaxError":
        return new InvalidArgumentError(error.message || fallbackMessage);
      case "DataError":
        return new PacketTooBigError(error.message || fallbackMessage);
      default:
        return new IoError(error.message || fallbackMessage);
    }
  }
  return new IoError(fallbackMessage);
}

export function raceAbort<T>(signal: AbortSignal | undefined, promise: Promise<T>): Promise<T> {
  if (!signal) {
    return promise;
  }
  if (signal.aborted) {
    return Promise.reject(abortError(signal));
  }
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => reject(abortError(signal));
    signal.addEventListener("abort", onAbort, { once: true });
    promise.then(
      value => {
        signal.removeEventListener("abort", onAbort);
        resolve(value);
      },
      reason => {
        signal.removeEventListener("abort", onAbort);
        reject(reason);
      },
    );
  });
}
