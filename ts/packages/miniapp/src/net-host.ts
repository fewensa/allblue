export interface MiniAppHostApi {
  canIUse?(feature: string): boolean;
  getDeviceInfo?(): { platform?: string };
  getSystemInfoSync?(): { platform?: string };
}
export interface SocketMessage {
  message: ArrayBuffer;
  localInfo?: { address: string; port: number };
  remoteInfo?: { address: string; port: number };
}
export interface HostSocket {
  onMessage(listener: (event: SocketMessage) => void): void;
  offMessage?(listener: (event: SocketMessage) => void): void;
  onError(listener: (error: unknown) => void): void;
  offError?(listener: (error: unknown) => void): void;
  onClose(listener: () => void): void;
  offClose?(listener: () => void): void;
  close(): void;
}
export interface WifiSocketBinding {
  bindWifi?(options: { BSSID: string }): void | PromiseLike<void>;
  onBindWifi?(listener: () => void): void;
  offBindWifi?(listener: () => void): void;
}
export interface TcpSocket extends HostSocket, WifiSocketBinding {
  onConnect(listener: () => void): void;
  offConnect?(listener: () => void): void;
  connect(options: { address: string; port: number; bindWifi?: boolean; timeout?: number }): void | PromiseLike<void>;
  write(data: ArrayBuffer): void;
}
/** Optional Wi-Fi binding is an adapter capability. Standard wx UDP sockets only bind a port. */
export interface UdpSocket extends HostSocket, WifiSocketBinding {
  bind(port?: number): number;
  setBroadcast?(enabled: boolean): void;
  send(options: { address: string; port: number; message: ArrayBuffer }): void;
}
export interface LocalService {
  ip: string;
  port: number;
  serviceName: string;
  serviceType: string;
}
type HostCompletion = { success: (value: { errMsg?: string }) => void; fail: (error: unknown) => void };
export interface MiniAppNetApi extends MiniAppHostApi {
  getLocalIPAddress?(options: {
    success: (value: { localip: string; netmask?: string; errMsg?: string }) => void;
    fail: (error: unknown) => void;
  }): unknown;
  createTCPSocket?(): TcpSocket;
  createUDPSocket?(): UdpSocket;
  startLocalServiceDiscovery?(options: HostCompletion & { serviceType: string }): unknown;
  stopLocalServiceDiscovery?(options: HostCompletion): unknown;
  onLocalServiceFound?(listener: (service: LocalService) => void): void;
  offLocalServiceFound?(listener: (service: LocalService) => void): void;
  onLocalServiceDiscoveryStop?(listener: () => void): void;
  offLocalServiceDiscoveryStop?(listener: () => void): void;
}
export interface HostAccessPoint {
  SSID: string;
  BSSID?: string;
  secure?: boolean;
  security?: import("@allbluex/core").WifiSecurity;
  signalStrength?: number;
  RSSI?: number;
  timestamp?: number;
  seenTimestampMs?: number;
  frequency?: number;
  gatewayIp?: string;
  localIp?: string;
}
export type WifiList = { wifiList: HostAccessPoint[] };
export type WifiResult = { connected?: boolean; wifi?: HostAccessPoint; wifiList?: HostAccessPoint[]; errMsg?: string };
export type WifiParams = {
  startWifi: object;
  stopWifi: object;
  getWifiList: object;
  getConnectedWifi: { partialInfo?: boolean };
  connectWifi: { SSID: string; password: string; partialInfo?: boolean };
};
type WifiCalls = {
  [K in keyof WifiParams]?: (options: WifiParams[K] & {
    success: (value: WifiResult) => void;
    fail: (error: unknown) => void;
  }) => unknown;
};
export interface MiniAppWifiApi extends MiniAppHostApi, WifiCalls {
  onWifiConnected?(listener: (event: WifiResult) => void): void;
  offWifiConnected?(listener: (event: WifiResult) => void): void;
  onGetWifiList?(listener: (event: WifiList) => void): void;
  offGetWifiList?(listener: (event: WifiList) => void): void;
}
