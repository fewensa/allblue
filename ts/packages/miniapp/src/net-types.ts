import type { DeviceOptions as CoreOptions, NetDevice, NetDiscoveryOptions, SignalOptions } from "@allbluex/core";
export * from "@allbluex/core";

export interface NetDeviceOptions extends SignalOptions {
  transport: "net";
  net?: NetDiscoveryOptions;
  filter?: (device: NetDevice) => boolean;
}
export type DeviceOptions = CoreOptions | NetDeviceOptions;
