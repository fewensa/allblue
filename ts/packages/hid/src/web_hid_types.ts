import { ALLBlueError, CancelledError, deviceText } from "@allbluex/core";
import {
  ALLBlueHidError,
  HidBusyError,
  HidDisconnectedError,
  HidInvalidArgumentError,
  HidIoError,
  HidNotFoundError,
  HidPermissionError,
  HidTimeoutError,
  HidUnsupportedError,
  type ALLBlueHidInfo,
} from "./hid_types.js";

export interface WebHidReportItem {
  readonly reportSize?: number;
  readonly reportCount?: number;
}

export interface WebHidReportInfo {
  readonly reportId?: number;
  readonly items?: readonly WebHidReportItem[];
}

export interface WebHidCollectionInfo {
  readonly usagePage?: number;
  readonly usage?: number;
  readonly inputReports?: readonly WebHidReportInfo[];
  readonly outputReports?: readonly WebHidReportInfo[];
  readonly featureReports?: readonly WebHidReportInfo[];
}

export interface WebHidInputReportEvent extends Event {
  readonly device: WebHidDeviceLike;
  readonly reportId: number;
  readonly data: DataView;
}

export interface WebHidConnectionEvent extends Event {
  readonly device: WebHidDeviceLike;
}

export interface WebHidDeviceLike {
  readonly opened: boolean;
  readonly vendorId: number;
  readonly productId: number;
  readonly productName?: string | null;
  readonly collections?: readonly WebHidCollectionInfo[];
  open(): Promise<void>;
  close(): Promise<void>;
  sendReport(reportId: number, data: BufferSource): Promise<void>;
  sendFeatureReport(reportId: number, data: BufferSource): Promise<void>;
  receiveFeatureReport(reportId: number): Promise<DataView>;
  addEventListener(type: "inputreport", listener: (event: WebHidInputReportEvent) => void): void;
  removeEventListener(type: "inputreport", listener: (event: WebHidInputReportEvent) => void): void;
}

export interface WebHidHostLike {
  getDevices(): Promise<WebHidDeviceLike[]>;
  requestDevice(options: {
    filters: ReadonlyArray<{
      vendorId?: number;
      productId?: number;
      usagePage?: number;
      usage?: number;
    }>;
  }): Promise<WebHidDeviceLike[]>;
  addEventListener?(
    type: "connect" | "disconnect",
    listener: (event: WebHidConnectionEvent) => void,
  ): void;
  removeEventListener?(
    type: "connect" | "disconnect",
    listener: (event: WebHidConnectionEvent) => void,
  ): void;
}

const deviceRegistry = new WeakMap<WebHidDeviceLike, string>();
const deviceLookup = new Map<string, WeakRef<WebHidDeviceLike>>();
let nextDeviceSeq = 1;

export function getWebHid(): WebHidHostLike {
  const hid = (globalThis.navigator as unknown as { hid?: WebHidHostLike } | undefined)?.hid;
  if (!hid) {
    throw new HidUnsupportedError("WebHID API (navigator.hid) is unavailable");
  }
  return hid;
}

export function getOptionalWebHid(): WebHidHostLike | undefined {
  return (globalThis.navigator as unknown as { hid?: WebHidHostLike } | undefined)?.hid;
}

export function lookupRegisteredWebHidDevice(id: string): WebHidDeviceLike | undefined {
  return deviceLookup.get(id)?.deref();
}

export function mapWebHidError(error: unknown, fallback: string): Error {
  if (error instanceof ALLBlueError || error instanceof ALLBlueHidError) return error;
  if (error instanceof Error) {
    switch (error.name) {
      case "AbortError":
        return new CancelledError(error.message || fallback);
      case "NotFoundError":
        return new HidNotFoundError(error.message || fallback);
      case "NotAllowedError":
      case "SecurityError":
        return new HidPermissionError(error.message || fallback);
      case "NetworkError":
        return new HidDisconnectedError(error.message || fallback);
      case "NotSupportedError":
        return new HidUnsupportedError(error.message || fallback);
      case "InvalidStateError":
        return new HidBusyError(error.message || fallback);
      case "TimeoutError":
        return new HidTimeoutError(error.message || fallback);
      case "TypeError":
      case "RangeError":
        return new HidInvalidArgumentError(error.message || fallback);
      default:
        return new HidIoError(error.message || fallback);
    }
  }
  return new HidIoError(fallback);
}

function reportByteLength(reports: readonly WebHidReportInfo[] | undefined): number {
  if (!reports || reports.length === 0) return 0;
  let maxLen = 0;
  for (const report of reports) {
    let bits = 0;
    for (const item of report.items ?? []) {
      bits += (item.reportSize ?? 0) * (item.reportCount ?? 0);
    }
    maxLen = Math.max(maxLen, Math.ceil(bits / 8));
  }
  return maxLen;
}

export function deviceIdFor(device: WebHidDeviceLike): string {
  const existing = deviceRegistry.get(device);
  if (existing) {
    return existing;
  }
  const primary = device.collections?.[0];
  const vid = device.vendorId.toString(16).padStart(4, "0");
  const pid = device.productId.toString(16).padStart(4, "0");
  const up = (primary?.usagePage ?? 0).toString(16).padStart(4, "0");
  const id = `webhid:${vid}:${pid}:${up}:${nextDeviceSeq++}`;
  deviceRegistry.set(device, id);
  deviceLookup.set(id, new WeakRef(device));
  return id;
}

export function toHidInfo(device: WebHidDeviceLike): ALLBlueHidInfo {
  const id = deviceIdFor(device);
  const primary = device.collections?.[0];
  return {
    id,
    path: id,
    vid: device.vendorId,
    pid: device.productId,
    releaseNumber: 0,
    usagePage: primary?.usagePage ?? 0,
    usage: primary?.usage ?? 0,
    busType: "unknown",
    serialNumber: null,
    manufacturer: null,
    product: deviceText(device.productName) ?? null,
    maxInputReportLen: reportByteLength(primary?.inputReports),
    maxOutputReportLen: reportByteLength(primary?.outputReports),
    maxFeatureReportLen: reportByteLength(primary?.featureReports),
  };
}

export function toArrayBuffer(data: Uint8Array): ArrayBuffer {
  const copy = new Uint8Array(data.byteLength);
  copy.set(data);
  return copy.buffer;
}

export function copyView(view: DataView): Uint8Array {
  const out = new Uint8Array(view.byteLength);
  out.set(new Uint8Array(view.buffer, view.byteOffset, view.byteLength));
  return out;
}
