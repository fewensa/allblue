import type { ALLBlueDevice as CoreDevice, CustomFlowConfig, DeviceOptions as CoreOptions,
  Endpoint as CoreEndpoint, ReadOptions, SignalOptions } from "@allbluex/core";
import { transports as coreTransports } from "@allbluex/core";

export const transports = { ...coreTransports, net: 5 } as const;
export type Transport = keyof typeof transports;
export interface NetworkBinding {
  bindWifi?: boolean;
  bssid?: string;
}
interface NetEndpoint {
  transport: "net";
  ringCapacity?: number;
  customFlow?: CustomFlowConfig;
}
export interface TcpEndpoint extends NetEndpoint {
  protocol: "tcp";
  host: string;
  port: number;
  bindWifi?: boolean;
  bind?: NetworkBinding;
  connectTimeoutMs?: number;
}
export interface UdpEndpoint extends NetEndpoint {
  protocol: "udp";
  remoteHost: string;
  remotePort: number;
  localPort?: number;
  broadcast?: boolean;
  maxDatagramSize?: number;
}
export interface NetDetail {
  readonly kind: "net";
  readonly host: string;
  readonly port: number;
  readonly protocol: "tcp" | "udp";
  readonly rawProbeResponse: Uint8Array;
}
export interface NetDevice {
  readonly id: string;
  readonly name: string | null;
  readonly transport: "net";
  readonly detail: NetDetail;
  toEndpoint(): TcpEndpoint | UdpEndpoint;
}
export type Endpoint = CoreEndpoint | TcpEndpoint | UdpEndpoint;
export type ALLBlueDevice = CoreDevice | NetDevice;
export type DeviceDetail = ALLBlueDevice["detail"];
export interface UdpProbeSpec {
  target: string;
  port: number;
  payload: Uint8Array;
  responsePort?: number;
  intervalMs?: number;
}
export interface NetDiscoveryOptions {
  udpProbes?: readonly UdpProbeSpec[];
  tcpCandidates?: ReadonlyArray<Pick<TcpEndpoint, "host" | "port" | "connectTimeoutMs" | "bindWifi">>;
}
export interface NetDeviceOptions extends SignalOptions {
  transport: "net";
  net?: NetDiscoveryOptions;
  filter?: (device: NetDevice) => boolean;
}
export type DeviceOptions = CoreOptions | NetDeviceOptions;

export interface WifiAccessPoint {
  readonly ssid: string;
  readonly bssid?: string;
  readonly secure?: boolean;
  readonly signalStrength?: number;
  readonly frequency?: number;
}
export interface WifiHotspotInfo extends WifiAccessPoint {
  readonly gatewayIp?: string;
  readonly localIp?: string;
  readonly binding: NetworkBinding;
}
export interface WifiHotspotConfig extends ReadOptions {
  ssid: string;
  passphrase?: string;
  partialInfo?: boolean;
}
export interface WifiHotspotSession {
  readonly info: WifiHotspotInfo;
  close(): Promise<void>;
}
