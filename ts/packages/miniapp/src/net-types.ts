import type { DeviceOptions as CoreOptions, NetDevice, NetDiscoveryOptions as CoreNetDiscoveryOptions, UdpProbeSpec as CoreProbe, AccessOptions } from "@allbluex/core";
import type { Endpoint as CoreEndpoint, TcpEndpoint as CoreTcp, UdpEndpoint as CoreUdp, WifiHotspotConfig } from "@allbluex/core";
export * from "@allbluex/core";
export interface TcpEndpoint extends CoreTcp { wifi?: WifiHotspotConfig }
export interface UdpEndpoint extends CoreUdp { wifi?: WifiHotspotConfig }
export type Endpoint = Exclude<CoreEndpoint, { transport: "net" }> | TcpEndpoint | UdpEndpoint;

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

export interface NetDeviceOptions extends AccessOptions {
  transport: "net";
  net?: NetDiscoveryOptions;
  filter?: (device: NetDevice) => boolean;
}
export type DeviceOptions = CoreOptions | NetDeviceOptions;
