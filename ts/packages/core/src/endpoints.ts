import type { BleProfile, CustomFlowConfig, WriteMode } from "./flow.js";

interface BufferOptions { ringCapacity?: number }
export interface BleEndpoint extends BufferOptions {
  transport: "ble";
  device?: unknown;
  deviceId?: string;
  preferredMtu?: number;
  ivtFallbackOnCreditTimeout?: boolean;
  writeStallTimeoutMs?: number;
  acceptAllDevices?: boolean;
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
}
export interface ClassicEndpoint extends BufferOptions {
  transport: "classic";
  deviceId: string;
  rfcommChannel?: number;
  sppUuid?: string;
  mfiProtocol?: string;
  secure?: boolean;
  connectTimeoutMs?: number;
}
export interface UsbEndpoint extends BufferOptions {
  transport: "usb";
  vid?: number;
  pid?: number;
  /** Browser chooser filters, using WebUSB device filter fields. */
  filters?: Array<{ vendorId?: number; productId?: number; serialNumber?: string;
    classCode?: number; subclassCode?: number; protocolCode?: number }>;
  /** Start USB input transfers only when a reader requests data. */
  pullMode?: boolean;
  device?: unknown;
  deviceId?: string;
  configurationValue?: number;
  alternateSetting?: number;
  detachKernelDriver?: boolean;
  serialNumber?: string;
  interfaceNumber?: number;
  inEndpoint?: number;
  outEndpoint?: number;
  backend?: "auto" | "usbprint" | "winusb" | "libusb";
  androidFd?: number;
  openTimeoutMs?: number;
}
export interface SerialEndpoint extends BufferOptions {
  transport: "serial";
  path?: string;
  baudRate?: number;
  dataBits?: 5 | 6 | 7 | 8;
  parity?: "none" | "odd" | "even";
  stopBits?: 1 | 2;
  flowControl?: "none" | "rts-cts" | "xon-xoff";
  androidFd?: number;
  vid?: number;
  pid?: number;
}
export type Endpoint = BleEndpoint | ClassicEndpoint | UsbEndpoint | SerialEndpoint
  | import("./net.js").TcpEndpoint | import("./net.js").UdpEndpoint;
