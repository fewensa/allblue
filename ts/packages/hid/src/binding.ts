import { existsSync } from "node:fs";
import { join } from "node:path";
import { hidBusFromCode, hidErrorFromStatus, type ALLBlueHidInfo, type HidInputReport, type HidWriteReport } from "./hid_types.js";

export const enum HidOp {
  Open = 0,
  Loopback = 1,
  Devices = 2,
  WriteOutput = 3,
  ReadInput = 4,
  Clear = 5,
  SendFeature = 6,
  GetFeature = 7,
  Close = 8,
  WriteReport = 9,
}

export const enum HidWatchKind {
  Report = 0,
  Discover = 1,
}

export type HidHandle = object;
type RawHidWriteReport = Omit<HidWriteReport, "outcome" | "confirmation"> & { outcome: number; confirmation: number };

export interface RawHidInfo {
  readonly id: string;
  readonly path: string;
  readonly vid: number;
  readonly pid: number;
  readonly releaseNumber: number;
  readonly usagePage: number;
  readonly usage: number;
  readonly busType: number;
  readonly serialNumber: string | null;
  readonly manufacturer: string | null;
  readonly product: string | null;
  readonly maxInputReportLen: number;
  readonly maxOutputReportLen: number;
  readonly maxFeatureReportLen: number;
}

export interface HidNativeBinding {
  load(path: string): void;
  run(op: HidOp.Open, handle: null, path: string, aux: number | HidHandle): Promise<HidHandle>;
  run(op: HidOp.Loopback, handle: null, arg: null, aux: number): Promise<HidHandle>;
  run(op: HidOp.Devices, handle: null, arg: null, aux: number): Promise<RawHidInfo[]>;
  run(op: HidOp.WriteOutput, handle: HidHandle, reportId: number, payload: Uint8Array): Promise<number>;
  run(op: HidOp.WriteReport, handle: HidHandle, reportId: number, payload: object): Promise<RawHidWriteReport>;
  cancelWrites(handle: HidHandle): void;
  run(op: HidOp.ReadInput, handle: HidHandle, maxBytes: number, timeoutMs: number): Promise<HidInputReport>;
  run(op: HidOp.Clear | HidOp.Close, handle: HidHandle, arg: null, aux: number): Promise<void>;
  run(op: HidOp.SendFeature, handle: HidHandle, reportId: number, payload: Uint8Array): Promise<void>;
  run(op: HidOp.GetFeature, handle: HidHandle, reportId: number, maxLength: number): Promise<Uint8Array>;
  openToken(attempts: number, delayMs: number, timeoutMs: number): HidHandle | undefined;
  cancelOpen(control: HidHandle): void;
  discoveryCurrent(): boolean;
  discoveryStart(): HidHandle;
  discoveryNext(watcher: HidHandle): boolean | undefined;
  discoveryClose(watcher: HidHandle): void;
  discoveryStatus(subscription: HidHandle): boolean;
  observe<T>(kind: HidWatchKind, handle: HidHandle | null, capacity: number, notify: (value: T) => void): HidHandle;
  stop(token: HidHandle): Promise<void> | undefined;
  lock(fd: number): boolean;
}

let cachedBinding: HidNativeBinding | undefined;

export function hidAddon(): HidNativeBinding {
  if (cachedBinding) return cachedBinding;
  const prebuilt = join(__dirname, "../prebuilds", `${process.platform}-${process.arch}`, "allblue_hid_node.node");
  return cachedBinding = require(existsSync(prebuilt) ? prebuilt : "./allblue_hid_node.node") as HidNativeBinding;
}

export function translateHidError(error: unknown): unknown {
  if (error instanceof Error && "status" in error && typeof error.status === "number") {
    return hidErrorFromStatus(error.status, error.message);
  }
  return error;
}

export async function nativeHidCall<T>(call: () => Promise<T>): Promise<T> {
  try {
    return await call();
  } catch (error) {
    throw translateHidError(error);
  }
}

export function convertRawHidInfo(raw: RawHidInfo): ALLBlueHidInfo {
  return {
    id: raw.id,
    path: raw.path,
    vid: raw.vid,
    pid: raw.pid,
    releaseNumber: raw.releaseNumber,
    usagePage: raw.usagePage,
    usage: raw.usage,
    busType: hidBusFromCode(raw.busType),
    serialNumber: raw.serialNumber,
    manufacturer: raw.manufacturer,
    product: raw.product,
    maxInputReportLen: raw.maxInputReportLen,
    maxOutputReportLen: raw.maxOutputReportLen,
    maxFeatureReportLen: raw.maxFeatureReportLen,
  };
}
