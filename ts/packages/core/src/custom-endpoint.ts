import type { BleMtu, GattReadOptions } from "./ble-channel.js";
import type { BleProfileInfo } from "./ble-profile.js";
import type { DisconnectReason, Packet, SignalOptions, WriteConfirmation, WriteOptions } from "./channel.js";
import type { CustomFlowConfig, WriteMode } from "./flow.js";

export interface DriverSink {
  push(data: Uint8Array, source?: Omit<Packet, "data">): void;
  pushFlowControl(data: Uint8Array): void;
  notifyWriteReady(): void;
  disconnect(reason: DisconnectReason): void;
}

export interface DriverWriteControl {
  readonly signal: AbortSignal;
  submitted(): void;
}

export interface DriverWriteResult {
  confirmedBytes: number;
  deliveryUnknown?: boolean;
  error?: Error;
}

export interface CustomGatt {
  readCharacteristic(uuid: string, options?: GattReadOptions): Promise<Uint8Array>;
  profileInfo(): Promise<BleProfileInfo>;
  mtu(): Promise<BleMtu>;
  watchMtu?(options?: SignalOptions): ReadableStream<BleMtu>;
}

export interface CustomDriver {
  readonly maxPacketSize: number;
  readonly writeReady?: boolean;
  readonly gatt?: CustomGatt;
  attach(sink: DriverSink): void | Promise<void>;
  detach(sink: DriverSink): void | Promise<void>;
  writePacket(data: Uint8Array, control: DriverWriteControl,
    target: Pick<WriteOptions, "characteristicUuid" | "withResponse">): DriverWriteResult | number | Promise<DriverWriteResult | number>;
  close?(): void | Promise<void>;
}

/** A driver attached through the normal open path. Ownership defaults to borrowed. */
export interface CustomEndpoint {
  transport: "custom";
  driver: CustomDriver;
  ownership?: "borrowed" | "transferred";
  framing?: "stream" | "datagram";
  confirmation?: WriteConfirmation;
  observesSubmission?: boolean;
  ringCapacity?: number;
  writeMode?: WriteMode;
  customFlow?: CustomFlowConfig;
}
