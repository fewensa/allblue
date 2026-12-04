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
  profileInfo(): Promise<import("./ble-profile.js").BleProfileInfo>;
  mtu(): Promise<BleMtu>;
  watchMtu(options?: SignalOptions): ReadableStream<BleMtu>;
}

export function isBleChannel(channel: ALLBlueChannel): channel is BleChannel {
  return "readCharacteristic" in channel && "mtu" in channel && "profileInfo" in channel && "watchMtu" in channel;
}
