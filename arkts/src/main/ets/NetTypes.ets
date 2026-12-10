import { CustomFlowConfig, OverflowPolicy, ReadOptions, SignalOptions } from './Options';
import { EventStream } from './Stream';
import { Transport, WifiSecurity } from './Wire';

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
  readonly kind?: NetInterfaceKind;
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
  | ProcessWifiTarget | ProcessBindingTarget;
export interface ProcessWifiTarget { wifi: WifiHotspotConfig; binding?: undefined }
export interface ProcessBindingTarget { binding: NetworkBinding; wifi?: undefined }
export interface ProcessNetworkLease { close(): Promise<void> }
export enum NetProtocol {
  Tcp = 'tcp',
  Udp = 'udp',
}
export interface TcpKeepalive {
  idleSecs?: number;
  intervalSecs?: number;
  retries?: number;
}
interface BaseNetEndpoint {
  wifi?: WifiHotspotConfig;
  bind?: NetworkBinding;
  transport: Transport;
  ringCapacity?: number;
  customFlow?: CustomFlowConfig;
}
export interface TcpEndpoint extends BaseNetEndpoint {
  protocol: NetProtocol;
  host: string;
  port: number;
  bindWifi?: boolean;
  nodelay?: boolean;
  keepalive?: TcpKeepalive | null;
  overflowPolicy?: OverflowPolicy;
  readBufferCapacity?: number;
  recvBufferSize?: number;
  sendBufferSize?: number;
  connectTimeoutMs?: number;
}
export interface UdpEndpoint extends BaseNetEndpoint {
  protocol: NetProtocol;
  remoteHost: string;
  remotePort: number;
  multicastGroup?: string;
  localPort?: number;
  broadcast?: boolean;
  maxDatagramSize?: number;
}
/** A native UDP listener accepting datagrams from any peer. */
export interface UdpListenEndpoint extends BaseNetEndpoint {
  protocol: NetProtocol;
  remoteHost?: undefined;
  remotePort?: undefined;
  multicastGroup?: string;
  broadcast?: boolean;
  maxDatagramSize?: number;
  localPort: number;
}
export interface NetTxtRecord { readonly key: string; readonly value: Uint8Array }
export interface NetDetail {
  readonly kind: Transport;
  readonly host: string;
  readonly port: number;
  readonly protocol: NetProtocol;
  readonly bind?: NetworkBinding;
  readonly hostname?: string;
  readonly serviceInstanceName?: string;
  readonly serviceType?: string;
  readonly txtRecords?: readonly NetTxtRecord[];
  readonly rawProbeResponse: Uint8Array;
}
export interface NetDevice {
  readonly id: string;
  readonly name: string | null;
  readonly transport: Transport;
  readonly detail: NetDetail;
  toEndpoint(): TcpEndpoint | UdpEndpoint;
}
export type UdpProbeTarget = string | BroadcastProbeTarget | HostProbeTarget |
  DirectedBroadcastProbeTarget | HostSweepProbeTarget;
export interface BroadcastProbeTarget { kind: UdpProbeKind }
export interface HostProbeTarget { kind: UdpProbeKind; host: string }
export interface DirectedBroadcastProbeTarget { kind: UdpProbeKind; cidr: string }
export interface HostSweepProbeTarget { kind: UdpProbeKind; cidr: string; maxHosts: number }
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
  tcpCandidates?: readonly TcpDiscoveryCandidate[];
}
export interface TcpDiscoveryCandidate {
  host: string;
  port: number;
  connectTimeoutMs?: number;
  bindWifi?: boolean;
}
export interface SsidMatch { kind: SsidMatchKind; value: string }
export enum WifiBand {
  Ghz2_4 = '2.4ghz',
  Ghz5 = '5ghz',
  Ghz6 = '6ghz',
  Unknown = 'unknown',
}
export function wifiBandFromFrequencyMhz(mhz?: number): WifiBand {
  if (mhz !== undefined) {
    if (mhz >= 2400 && mhz <= 2500) return WifiBand.Ghz2_4;
    if (mhz >= 4900 && mhz <= 5900) return WifiBand.Ghz5;
    if (mhz >= 5925 && mhz <= 7125) return WifiBand.Ghz6;
  }
  return WifiBand.Unknown;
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
export enum WifiHotspotState {
  Connected = 'connected',
  Unknown = 'unknown',
  Lost = 'lost',
}

export interface WifiHotspotSession {
  readonly info: WifiHotspotInfo;
  watchState(options?: SignalOptions): EventStream<WifiHotspotState>;
  close(): Promise<void>;
}

export enum NetInterfaceKind {
  Unknown = 'unknown',
  Wifi = 'wifi',
  Ethernet = 'ethernet',
  Cellular = 'cellular',
  Loopback = 'loopback',
  Tunnel = 'tunnel',
}

export enum UdpProbeKind {
  SubnetBroadcast = 'subnetBroadcast',
  GlobalBroadcast = 'globalBroadcast',
  Multicast = 'multicast',
  Unicast = 'unicast',
  DirectedBroadcast = 'directedBroadcast',
  HostSweep = 'hostSweep',
}

export enum SsidMatchKind {
  Exact = 'exact',
  Prefix = 'prefix',
}
