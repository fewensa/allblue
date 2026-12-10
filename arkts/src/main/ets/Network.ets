import { abortable } from './Cancellation';
import { NativeHotspotSession, native, nativeCall, nativeSync } from './Native';
import { NetInterface, ProcessNetworkLease, ProcessNetworkTarget, WifiAccessPoint, WifiHotspotConfig,
  WifiHotspotInfo, WifiHotspotSession, WifiHotspotState } from './NetTypes';
import { ReadOptions, SignalOptions } from './Options';
import { OwnedStreams } from './OwnedStreams';
import { EventSink, EventStream, Stop } from './Stream';

class HotspotSession implements WifiHotspotSession {
  readonly info: WifiHotspotInfo;
  private readonly session: NativeHotspotSession;
  private readonly streams: OwnedStreams = new OwnedStreams();

  constructor(session: NativeHotspotSession) {
    this.session = session;
    this.info = session.info;
  }
  watchState(options?: SignalOptions): EventStream<WifiHotspotState> {
    return this.streams.watch<WifiHotspotState>((sink: EventSink<WifiHotspotState>): Stop => this.session.watchState(sink),
      options?.signal);
  }
  close(): Promise<void> { return this.streams.close(() => nativeCall(() => this.session.close())); }
}

class NetworkLease implements ProcessNetworkLease {
  private closing?: Promise<void>;
  private readonly closeNative: Stop;
  constructor(closeNative: Stop) { this.closeNative = closeNative; }
  close(): Promise<void> {
    if (this.closing === undefined) this.closing = nativeCall(this.closeNative);
    return this.closing;
  }
}

export class ProcessNetworkBinding {
  static async acquire(target: ProcessNetworkTarget): Promise<ProcessNetworkLease> {
    const lease = await nativeCall(() => native().acquireProcessNetwork(target));
    return new NetworkLease(() => lease.close());
  }
}

export class WifiHotspot {
  static cancelConnect(): void { nativeSync(() => native().cancelWifiConnect()); }
  static scan(options?: ReadOptions): Promise<WifiAccessPoint[]> {
    return abortable(options?.signal, () => nativeCall(() => native().scanWifi(options?.timeoutMs ?? 30000, options?.signal)));
  }
  static currentNetwork(): Promise<WifiAccessPoint | undefined> { return nativeCall(() => native().currentNetwork()); }
  static async connect(config: WifiHotspotConfig): Promise<WifiHotspotSession> {
    const session = await abortable(config.signal, () => nativeCall(() => native().connectWifi(config)),
      undefined, (late: NativeHotspotSession): Promise<void> => nativeCall(() => late.close()));
    return new HotspotSession(session);
  }
}

export class NetAccess {
  interfaces(): Promise<NetInterface[]> { return nativeCall(() => native().netInterfaces()); }
}
