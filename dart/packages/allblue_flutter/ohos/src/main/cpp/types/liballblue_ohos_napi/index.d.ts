export type NativeHandle = number;
export type Transport = 0 | 1 | 2 | 3 | 4 | 5;
export type Status = 0 | -1 | -2 | -3 | -4 | -5 | -6 | -7 | -8 | -9 | -10 | -11;
export type ConnectionState = 0 | 1 | 2 | 3;
export type DisconnectKind = 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7;
export type AccessState = 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12;

export interface NativeError extends Error {
  status: Status;
}

export interface HostRequest {
  operation: number;
  timeoutMs: number;
  handle: number;
  flags: number;
  arg0: number;
  arg1: number;
  arg2: number;
  arg3: number;
  text: string;
  data: Uint8Array;
  readLimit: number;
  uuid: Uint8Array;
}

export interface HostReply {
  status: Status;
  value: number;
  data?: Uint8Array;
  uuid?: Uint8Array;
  message?: string;
}

export type HostComplete = (reply: HostReply) => boolean;
export type HostDispatch = (request: HostRequest, complete: HostComplete) => void;

export interface NativeFlowDecision {
  creditDelta?: number;
  newMtu?: number;
}

export interface NativeFlow {
  initialCredits: number;
  initialMtu?: number;
  parsePacket: (data: Uint8Array) => NativeFlowDecision;
}

export interface NativeBinding {
  interfaceName?: string;
  interfaceIndex?: number;
  localIp?: string;
  networkHandle?: number;
}

export interface NativeWifiConfig {
  ssid: string;
  passphrase?: string;
  matchPrefix?: boolean;
  persistent?: boolean;
  security?: number;
  timeoutMs?: number;
}

export interface NativeWifiInfo extends NativeBinding {
  ssid: string;
  gatewayIp?: string;
  prefixLength?: number;
  bssid?: string;
  frequencyMhz?: number;
  rssi?: number;
}

export interface NativeBleUuidMatch {
  kind: 'exact' | 'prefix' | 'pattern';
  value: string;
}

export interface NativeBleProfileCandidate {
  service: NativeBleUuidMatch;
  write: NativeBleUuidMatch;
  notify?: NativeBleUuidMatch;
  flow?: NativeBleUuidMatch;
}

export interface NativeEndpoint {
  /** BLE=1, Classic=2, USB=3, Serial=4, TCP=5, UDP=6. */
  kind: number;
  deviceId?: string;
  connectTimeoutMs?: number;
  ringCapacity?: number;
  overflowPolicy?: number;
  profile?: number;
  profileCandidates?: NativeBleProfileCandidate[];
  serviceUuid?: string;
  writeUuid?: string;
  notifyUuid?: string;
  flowUuid?: string;
  writeWithResponse?: number;
  writeMode?: number;
  chunkSize?: number;
  overrideChunkSize?: number;
  preferredMtu?: number;
  ivtFallbackOnCreditTimeout?: boolean;
  writeStallTimeoutMs?: number;
  serviceSelectionOrder?: number;
  interChunkDelayMs?: number;
  customFlow?: NativeFlow;
  sppUuid?: string;
  mfiProtocol?: string;
  secure?: boolean;
  rfcommChannel?: number;
  vid?: number;
  pid?: number;
  serialNumber?: string;
  interfaceNumber?: number;
  inEndpoint?: number;
  outEndpoint?: number;
  configurationValue?: number;
  alternateSetting?: number;
  zeroLengthInPolicy?: number;
  openTimeoutMs?: number;
  backend?: number;
  detachKernelDriver?: number;
  path?: string;
  baudRate?: number;
  dataBits?: number;
  parity?: number;
  stopBits?: number;
  flowControl?: number;
  host?: string;
  port?: number;
  enableNagle?: boolean;
  disableKeepalive?: boolean;
  keepaliveIdleSeconds?: number;
  keepaliveIntervalSeconds?: number;
  keepaliveRetries?: number;
  recvBufferSize?: number;
  sendBufferSize?: number;
  localPort?: number;
  maxDatagramSize?: number;
  broadcast?: boolean;
  multicastGroup?: string;
  bind?: NativeBinding;
  wifi?: NativeWifiConfig;
}

export interface NativeTcpCandidate {
  host: string;
  port: number;
}

export interface NativeUdpProbe {
  target: number;
  payload: Uint8Array;
  port: number;
  host?: string;
  responsePort?: number;
  intervalMs?: number;
  startAfterMs?: number;
  maxHosts?: number;
}

export interface NativeNetDiscovery {
  bind?: NativeBinding;
  mdnsDestination?: string;
  mdnsServiceTypes?: string[];
  tcpCandidates?: NativeTcpCandidate[];
  udpProbes?: NativeUdpProbe[];
  interactive?: boolean;
  repeatResponses?: boolean;
  stopUdpOnFirstMatch?: boolean;
  deferUdpMatch?: boolean;
}

export interface NativeArguments {
  handle?: NativeHandle;
  openControl?: NativeHandle;
  id?: string;
  endpoint?: NativeEndpoint;
  interactive?: boolean;
  transport?: Transport;
  accessOperation?: number;
  timeoutMs?: number;
  maxAttempts?: number;
  delayMs?: number;
  queueCapacity?: number;
  includeCached?: boolean;
  net?: NativeNetDiscovery;
  data?: Uint8Array;
  length?: number;
  reportId?: number;
  writeMode?: number;
  withResponse?: number;
  onSubmitted?: () => void;
  serviceUuid?: string;
  characteristicUuid?: string;
  flow?: NativeFlow | null;
  bind?: NativeBinding;
  wifi?: NativeWifiConfig;
}

export interface ChannelSnapshot {
  state: ConnectionState;
  maxPacketSize: number;
  disconnectKind?: DisconnectKind;
  status?: Status;
  message?: string;
}

export interface OpenResult extends ChannelSnapshot {
  handle: NativeHandle;
}

export interface NativeDevice {
  id: string;
  transport: Transport;
  name?: string;
  path?: string;
  serialNumber?: string;
  rssi: number;
  connectable: boolean;
  paired: boolean;
  vid: number;
  pid: number;
  interfaceNumber?: number;
  manufacturerCompanyId?: number;
  manufacturerData?: Uint8Array;
  serviceUuids?: string[];
}

export interface NativeHidDevice {
  id: string;
  path?: string;
  name?: string;
  product?: string;
  manufacturer?: string;
  serialNumber?: string;
  vid: number;
  pid: number;
  releaseNumber: number;
  usagePage: number;
  usage: number;
  busType: number;
  maxInputReportLength: number;
  maxOutputReportLength: number;
  maxFeatureReportLength: number;
}

export interface NativeAccess {
  state: AccessState;
  message?: string;
  endpoint?: NativeEndpoint;
}

export interface NativePacket {
  data: Uint8Array;
  kind: number;
  serviceUuid?: string;
  characteristicUuid?: string;
  remoteIp?: string;
  remotePort?: number;
  source?: string;
}

export interface NativeHidReport {
  reportId: number;
  data: Uint8Array;
}

export interface NativeWriteReport {
  outcome: number;
  confirmation: number;
  status: Status;
  confirmedBytes: number;
  submittedUnknownBytes?: number;
  unsubmittedBytes: number;
  observesSubmission: boolean;
  message?: string;
}

export interface NativeHidWriteReport extends NativeWriteReport {
  reportId: number;
}

export interface NativeBleMtu {
  attMtu: number;
  maxWritePayload: number;
  peerLimit: number;
  effectivePayload: number;
}

export interface NativeBleProfile {
  serviceUuid?: string;
  writeUuid?: string;
  notifyUuid?: string;
  flowUuid?: string;
  writeWithResponse: number;
  writeMode: number;
}

export interface NativeNetInterface extends NativeBinding {
  kind: number;
  prefixLength: number;
}

export interface NativeTxtRecord {
  key: string;
  value: Uint8Array;
}

export interface NativeNetDevice {
  host: string;
  port: number;
  protocol: number;
  bind: NativeBinding;
  hostname?: string;
  serviceType?: string;
  serviceInstanceName?: string;
  rawProbeResponse?: Uint8Array;
  txtRecords: NativeTxtRecord[];
}

export interface NativeNetInfo {
  localIp?: string;
  remoteIp?: string;
  localPort: number;
  remotePort: number;
  localScopeId: number;
  remoteScopeId: number;
}

export type NativeEvent<T> = { kind: 'data'; value: T } | { kind: 'end' } | { kind: 'error'; error: NativeError };

export interface NativeModule {
  registerHost(dispatch: HostDispatch, capabilityMask: number): void;
  supportedTransports(): number;
  supportsTransport(transport: Transport): boolean;
  channelSnapshot(handle: NativeHandle): ChannelSnapshot;
  cancelWrites(handle: NativeHandle): void;
  cancelOpen(handle: NativeHandle): void;
  invoke(operation: 'open' | 'openLoopback', args: NativeArguments): Promise<OpenResult>;
  invoke(operation: 'devices', args: NativeArguments): Promise<NativeDevice[]>;
  invoke(operation: 'read' | 'readExact' | 'tryRead' | 'bleRead' | 'hidGetFeature', args: NativeArguments): Promise<Uint8Array>;
  invoke(operation: 'write' | 'hidWrite' | 'bleAdapterState', args: NativeArguments): Promise<number>;
  invoke(operation: 'writeReport' | 'bleWrite', args: NativeArguments): Promise<NativeWriteReport>;
  invoke(operation: 'clearReadBuffer' | 'setCustomFlow' | 'closeOpenControl' | 'releaseProcessNetwork' |
      'hidSendFeature' | 'hidClearReadBuffer' | 'hidClose' | 'hidCloseOpenControl' | 'acceptUdp', args: NativeArguments): Promise<void>;
  invoke(operation: 'close', args: NativeArguments): Promise<ChannelSnapshot>;
  invoke(operation: 'bleMtu', args: NativeArguments): Promise<NativeBleMtu>;
  invoke(operation: 'bleProfile', args: NativeArguments): Promise<NativeBleProfile>;
  invoke(operation: 'netInterfaces', args: NativeArguments): Promise<NativeNetInterface[]>;
  invoke(operation: 'netInfo', args: NativeArguments): Promise<NativeNetInfo>;
  invoke(operation: 'isDiscovering' | 'hidIsDiscovering', args: NativeArguments): Promise<boolean>;
  invoke(operation: 'accessStatus' | 'requestAccess', args: NativeArguments): Promise<NativeAccess>;
  invoke(operation: 'createOpenControl' | 'bindProcessNetwork' | 'hidOpen' | 'hidCreateOpenControl' | 'hidOpenLoopback', args: NativeArguments): Promise<NativeHandle>;
  /** Hotspot operations reject with status -7 on HarmonyOS. */
  invoke(operation: 'wifiScan' | 'wifiConnect' | 'wifiClose', args: NativeArguments): Promise<never>;
  invoke(operation: 'wifiCurrent', args: NativeArguments): Promise<NativeWifiInfo | null>;
  invoke(operation: 'hidDevices', args: NativeArguments): Promise<NativeHidDevice[]>;
  invoke(operation: 'hidRead', args: NativeArguments): Promise<NativeHidReport>;
  invoke(operation: 'hidWriteReport', args: NativeArguments): Promise<NativeHidWriteReport>;
  subscribe(operation: 'watchWifiState', args: NativeArguments, onEvent: (event: NativeEvent<number>) => void): Promise<never>;
  subscribe(operation: 'discoverNet', args: NativeArguments, onEvent: (event: NativeEvent<NativeNetDevice>) => void): Promise<NativeHandle>;
  subscribe(operation: 'discover', args: NativeArguments, onEvent: (event: NativeEvent<NativeDevice>) => void): Promise<NativeHandle>;
  subscribe(operation: 'hidDiscover', args: NativeArguments, onEvent: (event: NativeEvent<NativeHidDevice>) => void): Promise<NativeHandle>;
  subscribe(operation: 'watch', args: NativeArguments, onEvent: (event: NativeEvent<NativePacket>) => void): Promise<NativeHandle>;
  subscribe(operation: 'watchState' | 'watchBleAdapterState', args: NativeArguments, onEvent: (event: NativeEvent<number>) => void): Promise<NativeHandle>;
  subscribe(operation: 'watchDiscoveryState' | 'hidWatchDiscoveryState', args: NativeArguments, onEvent: (event: NativeEvent<boolean>) => void): Promise<NativeHandle>;
  subscribe(operation: 'watchBleMtu', args: NativeArguments, onEvent: (event: NativeEvent<NativeBleMtu>) => void): Promise<NativeHandle>;
  subscribe(operation: 'hidWatchInputReports', args: NativeArguments, onEvent: (event: NativeEvent<NativeHidReport>) => void): Promise<NativeHandle>;
  unsubscribe(handle: NativeHandle): Promise<void>;
}

declare const native: NativeModule;
export default native;
