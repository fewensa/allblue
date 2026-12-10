import { deviceText } from "./device.js";
import type { SignalOptions } from "./channel.js";
import type { ReadOptions } from "./channel.js";
import type { CustomFlowConfig } from "./flow.js";

export interface NetworkBinding {
  bindWifi?: boolean;
  bssid?: string;
  interfaceName?: string;
  interfaceIndex?: number;
  localIp?: string;
  networkHandle?: bigint;
}
/** A host-observed IPv4 address. MiniApp hosts may omit interface identity, type or prefix. */
export interface NetInterface extends NetworkBinding {
  readonly localIp: string;
  readonly prefixLen?: number;
  readonly kind?: "unknown" | "wifi" | "ethernet" | "cellular" | "loopback" | "tunnel";
}
/** Observed TCP addresses. Hosts may report only one endpoint, or neither. */
export interface NetInfo {
  readonly localIp?: string;
  readonly localPort?: number;
  readonly remoteIp?: string;
  readonly remotePort?: number;
  readonly localScopeId?: number;
  readonly remoteScopeId?: number;
}
export type ProcessNetworkTarget =
  | { wifi: WifiHotspotConfig; binding?: never }
  | { binding: NetworkBinding; wifi?: never };
export interface ProcessNetworkLease { close(): Promise<void> }
export type NetProtocol = "tcp" | "udp";
export interface TcpKeepalive {
  idleSecs?: number;
  intervalSecs?: number;
  retries?: number;
}
interface NetEndpoint {
  wifi?: WifiHotspotConfig;
  bind?: NetworkBinding;
  transport: "net";
  ringCapacity?: number;
  customFlow?: CustomFlowConfig;
}
export interface TcpEndpoint extends NetEndpoint {
  protocol: "tcp";
  host: string;
  port: number;
  bindWifi?: boolean;
  nodelay?: boolean;
  keepalive?: TcpKeepalive | null;
  overflowPolicy?: import("./endpoints.js").OverflowPolicy;
  readBufferCapacity?: number;
  recvBufferSize?: number;
  sendBufferSize?: number;
  connectTimeoutMs?: number;
}
export interface UdpEndpoint extends NetEndpoint {
  protocol: "udp";
  remoteHost: string;
  remotePort: number;
  multicastGroup?: string;
  localPort?: number;
  broadcast?: boolean;
  maxDatagramSize?: number;
}
/** A native UDP listener accepting datagrams from any peer. */
export type UdpListenEndpoint = Omit<UdpEndpoint, "remoteHost" | "remotePort"> & {
  remoteHost?: never;
  remotePort?: never;
  localPort: number;
};
export interface NetDetail {
  readonly kind: "net";
  readonly host: string;
  readonly port: number;
  readonly protocol: NetProtocol;
  readonly bind?: NetworkBinding;
  readonly hostname?: string;
  readonly serviceInstanceName?: string;
  readonly serviceType?: string;
  readonly txtRecords?: ReadonlyArray<{key: string; value: Uint8Array}>;
  readonly rawProbeResponse: Uint8Array;
}
export interface NetDevice {
  readonly id: string;
  readonly name: string | null;
  readonly transport: "net";
  readonly detail: NetDetail;
  toEndpoint(): TcpEndpoint | UdpEndpoint;
}
export type UdpProbeTarget = string | { kind: "subnetBroadcast" | "globalBroadcast" }
  | { kind: "multicast" | "unicast"; host: string }
  | { kind: "directedBroadcast"; cidr: string }
  | { kind: "hostSweep"; cidr: string; maxHosts: number };
export interface UdpProbeSpec {
  target: UdpProbeTarget;
  port: number;
  payload: Uint8Array;
  localPort?: number;
  responsePort?: number;
  intervalMs?: number;
  startAfterMs?: number;
}
export interface NetDiscoveryOptions {
  deduplicateResponses?: boolean;
  stopUdpOnFirstMatch?: boolean;
  bind?: NetworkBinding;
  mdnsServiceTypes?: readonly string[];
  mdnsDestination?: string;
  udpProbes?: readonly UdpProbeSpec[];
  tcpCandidates?: ReadonlyArray<Pick<TcpEndpoint, "host" | "port" | "connectTimeoutMs" | "bindWifi">>;
}
export const wifiSecurityCodes = { open: 0, wpa2Personal: 1, wpa3Personal: 2, unsupported: 3 } as const;
export type WifiSecurity = keyof typeof wifiSecurityCodes;
export type SsidMatch = { kind: "exact" | "prefix"; value: string };
export type WifiBand = "2.4ghz" | "5ghz" | "6ghz" | "unknown";
export function wifiBandFromFrequencyMhz(mhz?: number): WifiBand {
  if (mhz !== undefined) {
    if (mhz >= 2400 && mhz <= 2500) return "2.4ghz";
    if (mhz >= 4900 && mhz <= 5900) return "5ghz";
    if (mhz >= 5925 && mhz <= 7125) return "6ghz";
  }
  return "unknown";
}
export interface WifiAccessPoint {
  readonly security?: WifiSecurity;
  readonly ssid: string;
  readonly bssid?: string;
  readonly secure?: boolean;
  readonly rssiDbm?: number;
  readonly frequencyMhz?: number;
  readonly seenTimestampMs?: number;
  readonly band?: WifiBand;
  readonly signalStrength?: number;
  readonly frequency?: number;
}
export interface WifiHotspotInfo extends WifiAccessPoint {
  readonly prefixLen?: number;
  readonly gatewayIp?: string;
  readonly localIp?: string;
  readonly binding: NetworkBinding;
}
export interface WifiHotspotConfig extends ReadOptions {
  ssid: string | SsidMatch;
  security?: WifiSecurity;
  joinOnce?: boolean;
  passphrase?: string;
  partialInfo?: boolean;
}
export type WifiHotspotState = "connected" | "unknown" | "lost";

export interface WifiHotspotSession {
  readonly info: WifiHotspotInfo;
  watchState(options?: SignalOptions): ReadableStream<WifiHotspotState>;
  close(): Promise<void>;
}

export function netDevice(detail: NetDetail): NetDevice {
  const { host, port, protocol, bind } = detail;
  const binding = bind === undefined ? {} : { bind };
  return {
    id: `${protocol}://${host.includes(":") ? "[" + host + "]" : host}:${port}`, name: deviceText(detail.serviceInstanceName) ?? deviceText(detail.hostname) ?? null, transport: "net", detail,
    toEndpoint: () => protocol === "tcp" ? { transport: "net", protocol, host, port, ...binding }
      : { transport: "net", protocol, remoteHost: host, remotePort: port, ...binding },
  };
}
