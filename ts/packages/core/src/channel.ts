import type { ALLBlueDevice, Transport } from "./device.js";
import type { Endpoint } from "./endpoints.js";
import type { CustomFlowConfig, WriteMode } from "./flow.js";

export type ConnectionState = "connecting" | "connected" | "disconnecting" | "disconnected";
export interface SignalOptions { signal?: AbortSignal }
export interface DeviceOptions extends SignalOptions {
  transport?: Transport;
  net?: import("./net.js").NetDiscoveryOptions;
  filter?: (device: ALLBlueDevice) => boolean;
}
export interface ReadOptions extends SignalOptions { timeoutMs?: number }
export interface WriteOptions extends SignalOptions { mode?: WriteMode }
export interface WatchOptions extends SignalOptions { queueCapacity?: number }
export interface Packet {
  readonly data: Uint8Array;
  readonly serviceUuid?: string;
  readonly characteristicUuid?: string;
}
export interface ALLBlueChannel extends AsyncDisposable {
  readonly state: ConnectionState;
  readonly maxPacketSize: number;
  readonly writable: WritableStream<Uint8Array>;
  write(data: Uint8Array, options?: WriteOptions): Promise<void>;
  read(maxBytes?: number, options?: ReadOptions): Promise<Uint8Array>;
  readExact(length: number, options?: ReadOptions): Promise<Uint8Array>;
  tryRead(maxBytes?: number): Promise<Uint8Array>;
  clearReadBuffer(): Promise<void>;
  watch(options?: WatchOptions): ReadableStream<Uint8Array>;
  watchPackets?(options?: WatchOptions): ReadableStream<Packet>;
  watchState(options?: SignalOptions): ReadableStream<ConnectionState>;
  setCustomFlow(config: CustomFlowConfig | null, options?: SignalOptions): Promise<void>;
  close(): Promise<void>;
  [Symbol.asyncDispose](): Promise<void>;
}
export interface ALLBlueNamespace<Channel extends ALLBlueChannel = ALLBlueChannel> {
  open(endpoint: Endpoint, options?: SignalOptions): Promise<Channel>;
  devices(options?: DeviceOptions): Promise<ALLBlueDevice[]>;
  discover(options?: DeviceOptions): ReadableStream<ALLBlueDevice>;
}
