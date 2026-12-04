import type { ALLBlueChannel, ReadOptions, SignalOptions } from "./channel.js";

export interface BleMtu {
  readonly attMtu?: number;
  readonly maxWritePayload?: number;
  readonly peerLimit?: number;
  readonly effectivePayload: number;
}
export interface GattReadOptions extends ReadOptions { serviceUuid?: string }
export interface BleChannel extends ALLBlueChannel {
  readCharacteristic(characteristicUuid: string, options?: GattReadOptions): Promise<Uint8Array>;
  mtu(): Promise<BleMtu>;
  watchMtu(options?: SignalOptions): ReadableStream<BleMtu>;
}
