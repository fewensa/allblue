import type { DeviceOptions as CoreOptions, NetDevice, NetDiscoveryOptions as CoreNetDiscoveryOptions, UdpProbeSpec as CoreProbe, SignalOptions } from "@allbluex/core";
export * from "@allbluex/core";

export type UdpProbeTarget = CoreProbe["target"]
  | { kind: "directedBroadcast"; cidr: string }
  | { kind: "hostSweep"; cidr: string; maxHosts: number };
export interface UdpProbeSpec extends Omit<CoreProbe, "target"> {
  target: UdpProbeTarget;
  startAfterMs?: number;
}
export interface NetDiscoveryOptions extends Omit<CoreNetDiscoveryOptions, "udpProbes"> {
  udpProbes?: readonly UdpProbeSpec[];
  stopUdpOnFirstMatch?: boolean;
}

export interface NetDeviceOptions extends SignalOptions {
  transport: "net";
  net?: NetDiscoveryOptions;
  filter?: (device: NetDevice) => boolean;
}
export type DeviceOptions = CoreOptions | NetDeviceOptions;
