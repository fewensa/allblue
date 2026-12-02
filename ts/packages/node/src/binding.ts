import { existsSync } from "node:fs";
import { join } from "node:path";
import { errorFromStatus } from "@allbluex/core";
import type { RawDevice } from "./device.js";

export const enum Op { Open, Loopback, Devices, Write, Read, Exact, TryRead, Clear, SetFlow, Close }
export const enum StreamKind { Data, State, Discover, Packet }
export type Handle = object;
export interface Binding {
  load(path: string): void;
  run(op: Op.Open | Op.Loopback, handle: null, arg: unknown, aux: number): Promise<Handle>;
  run(op: Op.Devices, handle: null, arg: number, aux: number): Promise<RawDevice[]>;
  run(op: Op.Read | Op.Exact | Op.TryRead, handle: Handle, arg: number, aux: number): Promise<Uint8Array>;
  run(op: Op.Write | Op.Clear | Op.SetFlow | Op.Close, handle: Handle, arg: unknown, aux: number): Promise<void>;
  inspect(handle: Handle, field: number): number;
  observe<T>(kind: StreamKind, handle: Handle | null, option: number, notify: (value: T) => void): Handle;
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
