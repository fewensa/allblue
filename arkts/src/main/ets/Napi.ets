import type { NativeArguments, NativeDevice, NativeHandle, NativeHidDevice as BridgeHidInfo,
  NativeModule, NativeNetDevice } from 'liballblue_ohos_napi.so';
import { AccessRequest } from './AccessTypes';
import { AbortSignal } from './Cancellation';
import { ALLBlueDevice, DeviceRecord, deviceText } from './Device';
import { UnsupportedError } from './Errors';
import { HidFilter } from './HidTypes';
import { NativeAccessResult, NativeAccessoryEvent, NativeApi, NativeHidDevice, NativeHidInfo,
  NativeHotspotSession, NativeLease, NativeOpenOptions } from './Native';
import { NetInterface, ProcessNetworkTarget, WifiAccessPoint, WifiHotspotConfig,
  wifiBandFromFrequencyMhz } from './NetTypes';
import { napiCall, napiSync, napiWatch, withOpenControl } from './NapiCalls';
import { NapiChannel } from './NapiChannel';
import { NapiHid } from './NapiHid';
import { bleAdapter, device, hidInfo, networkDevice, networkInterface, preparedEndpoint } from './NapiModels';
import { napiBinding, napiEndpoint, napiNetDiscovery, napiWifi } from './NapiOptions';
import { DeviceOptions, Endpoint, NetEndpoint, OpenRetry } from './Options';
import { EventSink, Stop } from './Stream';
import { AccessOperation, BleAdapterState, Transport, TransportCode, transportCode } from './Wire';

function identity<T>(value: T): T { return value; }

function accessOperation(operation: AccessOperation): number {
  switch (operation) {
    case AccessOperation.Discover: return 1;
    case AccessOperation.Open: return 2;
    case AccessOperation.Select: return 3;
    case AccessOperation.Pair: return 4;
    case AccessOperation.LocalNetwork: return 5;
  }
}

class ProcessLease implements NativeLease {
  private readonly release: Stop;
  constructor(release: Stop) { this.release = release; }
  close(): Promise<void> { return this.release(); }
}

export class NapiApi implements NativeApi {
  private readonly native: NativeModule;
  constructor(native: NativeModule) { this.native = native; }

  supportedTransports(): number { return napiSync(() => this.native.supportedTransports()); }
  async devices(transport: TransportCode): Promise<DeviceRecord[]> {
    return (await napiCall(() => this.native.invoke('devices', { transport: transport }))).map(device);
  }
  discover(transport: TransportCode, options: DeviceOptions, sink: EventSink<DeviceRecord>): Stop {
    if (transport === TransportCode.Net) return this.discoverNet(options, sink);
    const args: NativeArguments = { transport: transport, interactive: options.interactive,
      includeCached: options.classic === undefined ? undefined : options.classic.includeCached ?? true,
      queueCapacity: options.queueCapacity };
    return napiWatch<DeviceRecord, NativeDevice>(this.native, sink,
      callback => this.native.subscribe('discover', args, callback),
      (value: NativeDevice): DeviceRecord | undefined => this.filter(options, device(value)));
  }
  private filter(options: DeviceOptions, record: DeviceRecord): DeviceRecord | undefined {
    return options.filter === undefined || options.filter(new ALLBlueDevice(record)) ? record : undefined;
  }
  private discoverNet(options: DeviceOptions, sink: EventSink<DeviceRecord>): Stop {
    const defer = options.net?.stopUdpOnFirstMatch === true && options.filter !== undefined;
    const args: NativeArguments = { queueCapacity: options.queueCapacity,
      net: napiNetDiscovery(options.net, options.interactive ?? false, defer) };
    let accepted = false;
    let subscription: Promise<NativeHandle> | undefined;
    return napiWatch<DeviceRecord, NativeNetDevice>(this.native, sink, callback => {
      subscription = Promise.resolve().then(() => this.native.subscribe('discoverNet', args, callback));
      return subscription;
    }, (value: NativeNetDevice): DeviceRecord | undefined => {
      const record = networkDevice(value);
      const isProbe = value.protocol === 1 && value.serviceType === undefined;
      if ((accepted && isProbe) || this.filter(options, record) === undefined || sink.done) return undefined;
      if (defer && isProbe) {
        accepted = true;
        subscription?.then(async (handle: NativeHandle): Promise<void> => {
          if (!sink.done) await napiCall(() => this.native.invoke('acceptUdp', { handle: handle }));
        }).catch((error: Error): void => sink.fail(error));
      }
      return record;
    });
  }
  isDiscovering(transport: TransportCode): Promise<boolean> {
    return napiCall(() => this.native.invoke('isDiscovering', { transport: transport }));
  }
  watchDiscoveryState(transport: TransportCode, sink: EventSink<boolean>): Stop {
    return napiWatch<boolean, boolean>(this.native, sink, callback =>
      this.native.subscribe('watchDiscoveryState', { transport: transport }, callback), identity<boolean>);
  }

  async open(endpoint: Endpoint, options: NativeOpenOptions): Promise<NapiChannel> {
    const args = napiEndpoint(endpoint);
    const result = await withOpenControl(this.native, options.retry, options.signal, (control?: NativeHandle) =>
      this.native.invoke('open', { endpoint: args, interactive: options.interactive, openControl: control }));
    const channel = new NapiChannel(this.native, result);
    if (endpoint.transport === Transport.Net) {
      const flow = (endpoint as NetEndpoint).customFlow;
      if (flow !== undefined) {
        try {
          await channel.setCustomFlow(flow, options.signal);
        } catch (error) {
          await channel.close().catch((): void => {});
          throw error;
        }
      }
    }
    return channel;
  }
  openBle(endpoint: Endpoint, options: NativeOpenOptions): Promise<NapiChannel> { return this.open(endpoint, options); }
  async openCustomLoopback(): Promise<NapiChannel> {
    return new NapiChannel(this.native, await napiCall(() => this.native.invoke('openLoopback', {})));
  }

  async access(request: AccessRequest, interactive: boolean, signal?: AbortSignal): Promise<NativeAccessResult> {
    if (interactive && request.operation === AccessOperation.Pair && request.handler !== undefined) {
      throw new UnsupportedError('HarmonyOS pairing is managed by the system');
    }
    const original = request.endpoint;
    const endpoint = original === undefined ? undefined : napiEndpoint(original);
    const retry: OpenRetry | undefined = request.timeoutMs === undefined ? undefined :
      { maxAttempts: 1, delayMs: 0, timeoutMs: request.timeoutMs };
    const raw = await withOpenControl(this.native, retry, signal, (control?: NativeHandle) =>
      this.native.invoke(interactive ? 'requestAccess' : 'accessStatus', {
        accessOperation: accessOperation(request.operation), transport: transportCode(request.transport ?? Transport.All),
        endpoint: endpoint, openControl: control, interactive: interactive,
      }));
    return { status: raw.state, message: raw.message,
      endpoint: original === undefined || raw.endpoint === undefined ? undefined : preparedEndpoint(original, raw.endpoint) };
  }
  async bleAdapterState(): Promise<BleAdapterState> {
    return bleAdapter(await napiCall(() => this.native.invoke('bleAdapterState', {})));
  }
  watchBleAdapterState(sink: EventSink<BleAdapterState>): Stop {
    return napiWatch<BleAdapterState, number>(this.native, sink,
      callback => this.native.subscribe('watchBleAdapterState', {}, callback), bleAdapter);
  }
  async showAccessoryPicker(): Promise<void> {
    throw new UnsupportedError('Apple ExternalAccessory picking is unavailable on HarmonyOS');
  }
  watchAccessories(_sink: EventSink<NativeAccessoryEvent>): Stop {
    throw new UnsupportedError('Apple ExternalAccessory notifications are unavailable on HarmonyOS');
  }
  async netInterfaces(): Promise<NetInterface[]> {
    return (await napiCall(() => this.native.invoke('netInterfaces', {}))).map(networkInterface);
  }
  async acquireProcessNetwork(target: ProcessNetworkTarget): Promise<NativeLease> {
    const handle = await napiCall(() => this.native.invoke('bindProcessNetwork', {
      wifi: napiWifi(target.wifi), bind: napiBinding(target.binding), interactive: target.wifi !== undefined,
    }));
    return new ProcessLease(() => napiCall(() => this.native.invoke('releaseProcessNetwork', { handle: handle })));
  }
  scanWifi(timeoutMs: number): Promise<WifiAccessPoint[]> {
    return napiCall(() => this.native.invoke('wifiScan', { timeoutMs: timeoutMs }));
  }
  async currentNetwork(): Promise<WifiAccessPoint | undefined> {
    const raw = await napiCall(() => this.native.invoke('wifiCurrent', {}));
    if (raw === null) return undefined;
    const ssid = deviceText(raw.ssid);
    if (ssid === undefined) return undefined;
    return { ssid: ssid, bssid: deviceText(raw.bssid), frequencyMhz: raw.frequencyMhz, rssiDbm: raw.rssi,
      frequency: raw.frequencyMhz, signalStrength: raw.rssi, band: wifiBandFromFrequencyMhz(raw.frequencyMhz) };
  }
  connectWifi(config: WifiHotspotConfig): Promise<NativeHotspotSession> {
    return napiCall(() => this.native.invoke('wifiConnect', { wifi: napiWifi(config) }));
  }
  cancelWifiConnect(): void {
    // HarmonyOS does not start a hotspot association that this method could cancel.
  }

  async hidDevices(): Promise<NativeHidInfo[]> {
    return (await napiCall(() => this.native.invoke('hidDevices', {}))).map(hidInfo);
  }
  hidDiscover(interactive: boolean, capacity: number, sink: EventSink<NativeHidInfo>): Stop {
    return napiWatch<NativeHidInfo, BridgeHidInfo>(this.native, sink, callback =>
      this.native.subscribe('hidDiscover', { interactive: interactive, queueCapacity: capacity }, callback), hidInfo);
  }
  hidIsDiscovering(): Promise<boolean> { return napiCall(() => this.native.invoke('hidIsDiscovering', {})); }
  hidWatchDiscoveryState(sink: EventSink<boolean>): Stop {
    return napiWatch<boolean, boolean>(this.native, sink,
      callback => this.native.subscribe('hidWatchDiscoveryState', {}, callback), identity<boolean>);
  }
  async hidOpen(path: string, options: NativeOpenOptions, _filters?: readonly HidFilter[]): Promise<NativeHidDevice> {
    const handle = await withOpenControl(this.native, options.retry, options.signal,
      (control?: NativeHandle) => this.native.invoke('hidOpen', { id: path, openControl: control }), true);
    return new NapiHid(this.native, handle);
  }
  async hidOpenCustomLoopback(): Promise<NativeHidDevice> {
    return new NapiHid(this.native, await napiCall(() => this.native.invoke('hidOpenLoopback', {})));
  }
}
