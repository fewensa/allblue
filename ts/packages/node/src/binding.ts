import { existsSync } from "node:fs";
import { join } from "node:path";
import { errorFromStatus, type WriteReport } from "@allbluex/core";
import type { RawDevice } from "./device.js";

export const enum Op { Open, Loopback, Devices, Write, Read, Exact, TryRead, Clear, SetFlow, Close, WifiScan, WifiCurrent, WifiConnect, WifiClose, BleAdapter, BleRead, BleMtu, BleProfile, BleWatchAdapter, BleWatchMtu, Access, WriteReport }
export const enum StreamKind { Data, State, Discover, Packet, Net, Classic }
export type Handle = object;
export type RawAccess = { status: number; message?: string; target?: { identity?: string; protocol?: string } };
export type RawPairingPrompt = { ticket: bigint; kind: number; deviceId: string; displayPin?: string; passkey?: number };
type RawWriteReport = Omit<WriteReport, "outcome" | "confirmation"> & { outcome: number; confirmation: number };
export interface Binding {
  load(path: string): void;
  supportedTransports?(): number;
  run(op: Op.Open | Op.Loopback, handle: null, arg: unknown, aux: number): Promise<Handle>;
  run(op: Op.Access, handle: null, arg: object, aux: number): Promise<RawAccess>;
  run(op: Op.Devices, handle: null, arg: number, aux: number): Promise<RawDevice[]>;
  run(op: Op.Read | Op.Exact | Op.TryRead, handle: Handle, arg: number, aux: number): Promise<Uint8Array>;
  run(op: Op.Write | Op.Clear | Op.SetFlow | Op.Close, handle: Handle, arg: unknown, aux: number): Promise<void>;
  run(op: Op.WriteReport, handle: Handle, arg: unknown, aux: number): Promise<RawWriteReport>;
  run(op: Op.WifiScan, handle: null, arg: number, aux: number): Promise<import("@allbluex/core").WifiAccessPoint[]>;
  run(op: Op.WifiCurrent, handle: null, arg: null, aux: number): Promise<import("@allbluex/core").WifiHotspotInfo | null>;
  run(op: Op.WifiConnect, handle: null, arg: object, aux: number): Promise<{info: import("@allbluex/core").WifiHotspotInfo; handle: Handle}>;
  run(op: Op.WifiClose, handle: null, arg: Handle, aux: number): Promise<void>;
  accessoryStart(watch: false, timeoutMs: number): Promise<void>;
  accessoryStart(watch: true, timeoutMs: number): Promise<Handle>;
  accessoryNext(token: Handle): { attached: boolean; device: RawDevice } | null;
  accessoryClose(token: Handle): void;
  run(op: Op.BleAdapter, handle: null, arg: null, aux: number): Promise<number>;
  run(op: Op.BleWatchAdapter | Op.BleWatchMtu, handle: Handle | null, arg: null, aux: number): Promise<Handle>;
  run(op: Op.BleRead, handle: Handle, arg: object, aux: number): Promise<Uint8Array>;
  run(op: Op.BleMtu, handle: Handle, arg: null, aux: number): Promise<import("@allbluex/core").BleMtu>;
  run(op: Op.BleProfile, handle: Handle, arg: null, aux: number): Promise<Omit<import("@allbluex/core").BleProfileInfo, "writeMode"> & {mode: number}>;
  bleListen<T>(token: Handle, callback: (value: T | Error | null) => void): void;
  bleStop(token: Handle): void;
  pairingCreate(timeoutMs: number): Handle;
  pairingTake(handle: Handle): RawPairingPrompt | undefined;
  pairingReply(handle: Handle, ticket: bigint, decision: number, pin?: string): void;
  pairingCancel(handle: Handle): void;
  pairingClose(handle: Handle): void;
  openToken(retry: import("@allbluex/core").OpenRetry | null): Handle | undefined;
  cancelOpen(token: Handle): void;
  startQueuedDiscovery(transport: number, token: Handle): Promise<Handle>;
  nextQueuedDiscovery(watcher: Handle): RawDevice | null | undefined;
  closeQueuedDiscovery(watcher: Handle): void;
  discoveryCurrent(transport: number): boolean;
  discoveryObserve(transport: number, notify: (value: boolean | Error) => void): Handle;
  discoveryStop(token: Handle): void;
  wifiToken(): Handle | undefined;
  wifiCancel(token: Handle): void;
  wifiWatchState?(session: Handle): Handle;
  wifiStateNext(token: Handle): number | null | undefined;
  wifiStateStop(token: Handle): void;
  netInterfaces(): import("@allbluex/core").NetInterface[];
  acceptUdp(subscription: Handle): void;
  netInfo(handle: Handle): import("@allbluex/core").NetInfo;
  inspect(handle: Handle, field: number): number;
  disconnectReason(handle: Handle): { kind: number; status?: number; message?: string } | undefined;
  cancelWrites(handle: Handle): void;
  observe<T>(kind: StreamKind, handle: Handle | null, option: number | object, notify: (value: T) => void): Handle;
  stop(subscription: Handle): Promise<void> | undefined;
  lock(fd: number): boolean;
}
let binding: Binding | undefined;
export function addon(): Binding {
  if (binding) return binding;
  const prebuilt = join(__dirname, "../prebuilds", `${process.platform}-${process.arch}`, "allblue_node.node");
  return binding = require(existsSync(prebuilt) ? prebuilt : "./allblue_node.node") as Binding;
}
export function translate(error: unknown): unknown {
  if (error instanceof Error && "status" in error && typeof error.status === "number") {
    return errorFromStatus(error.status, error.message);
  }
  return error;
}
export async function nativeCall<T>(call: () => Promise<T>): Promise<T> {
  try { return await call(); } catch (error) { throw translate(error); }
}
