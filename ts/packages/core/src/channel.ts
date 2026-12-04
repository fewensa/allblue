import type { OpenOptions } from "./open-retry.js";
import type { AccessOptions } from "./access.js";
import type { ALLBlueDevice, Transport } from "./device.js";
import type { Endpoint } from "./endpoints.js";
import type { CustomFlowConfig, WriteMode } from "./flow.js";

export type ConnectionState = "connecting" | "connected" | "disconnecting" | "disconnected";
export type DisconnectKind = "localClose" | "deviceRemoved" | "bluetoothLinkLost" | "networkLost"
  | "peerClosed" | "transportError" | "unknown";
export interface DisconnectReason {
  readonly kind: DisconnectKind;
  readonly status?: number;
  readonly message?: string;
}
export interface SignalOptions { signal?: AbortSignal }
export interface ClassicDiscoveryOptions { includeCached?: boolean }
export interface DeviceOptions extends AccessOptions {
  transport?: Transport;
  classic?: ClassicDiscoveryOptions;
  net?: import("./net.js").NetDiscoveryOptions;
  filter?: (device: ALLBlueDevice) => boolean;
}
export interface ReadOptions extends SignalOptions { timeoutMs?: number }
export interface WriteOptions extends SignalOptions { mode?: WriteMode; characteristicUuid?: string; withResponse?: boolean }
export interface WriteReportOptions extends Omit<WriteOptions, "signal"> { onSubmitted?: () => void }
export type WriteOutcome = "success" | "failure" | "cancelled";
export type WriteConfirmation = "driverAccepted" | "osAccepted" | "peerAcknowledged";
export interface WriteReport {
  readonly outcome: WriteOutcome;
  readonly confirmation: WriteConfirmation;
  readonly confirmedBytes: number;
  readonly submittedUnknownBytes: number | null;
  readonly unsubmittedBytes: number;
  readonly observesSubmission: boolean;
  readonly error?: Error;
}
export interface WatchOptions extends SignalOptions { queueCapacity?: number }
export type PacketKind = "data" | "flowControl";
export interface Packet {
  readonly kind?: PacketKind;
  readonly remoteIp?: string;
  readonly remotePort?: number;
  readonly source?: string;
  readonly data: Uint8Array;
  readonly serviceUuid?: string;
  readonly characteristicUuid?: string;
}
export interface ALLBlueChannel extends AsyncDisposable {
  readonly state: ConnectionState;
  readonly disconnectReason?: DisconnectReason | undefined;
  readonly maxPacketSize: number;
  readonly writable: WritableStream<Uint8Array>;
  write(data: Uint8Array, options?: WriteOptions): Promise<void>;
  writeReport(data: Uint8Array, options?: WriteReportOptions): Promise<WriteReport>;
  cancelWrites(): void;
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
export interface ALLBlueNamespace<Channel extends ALLBlueChannel = ALLBlueChannel, Target = Endpoint> {
  open(endpoint: Target, options?: OpenOptions): Promise<Channel>;
  devices(options?: DeviceOptions): Promise<ALLBlueDevice[]>;
  discover(options?: DeviceOptions): ReadableStream<ALLBlueDevice>;
}
