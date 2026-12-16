import { DisconnectedError, InvalidArgumentError, UnsupportedError, type ReadOptions, wifiBandFromFrequencyMhz } from "@allbluex/core";
import { host, type MiniAppConfig } from "./host.js";
import { invoke, netError } from "./host-call.js";
import type { HostAccessPoint, MiniAppWifiApi, WifiList, WifiParams, WifiResult } from "./net-host.js";
import type { WifiAccessPoint, WifiHotspotConfig, WifiHotspotInfo, WifiHotspotSession } from "./net-types.js";
import { size } from "./ring.js";
import { HotspotStateWatches, visibleSsid } from "./hotspot-state.js";
import { bounded, check } from "./wait.js";

export function call<K extends keyof WifiParams>(api: MiniAppWifiApi, key: K, params: WifiParams[K]) {
  const method = api[key] as ((options: WifiParams[K] & {
    success: (value: WifiResult) => void; fail: (error: unknown) => void;
  }) => unknown) | undefined;
  if (!method) return Promise.reject(new UnsupportedError(`Host does not implement ${key}`));
  return invoke<WifiResult>((success, fail) => method.call(api, { ...params, success, fail }), netError);
}

// startWifi/stopWifi affect the entire host. Keep it started until the last user releases it.
class WifiManager {
  private users = 0;
  private queue = Promise.resolve();
  constructor(private api: MiniAppWifiApi) {}
  private schedule(op: () => Promise<void>) {
    const next = this.queue.then(op);
    this.queue = next.catch(() => {});
    return next;
  }
  acquire() {
    let acquired = false;
    let closing: Promise<void> | undefined;
    const ready = this.schedule(async () => {
      if (!this.users) await call(this.api, "startWifi", {});
      acquired = true;
      this.users++;
    });
    return { ready, release: () => closing ??= this.schedule(async () => {
      if (acquired && --this.users === 0) await call(this.api, "stopWifi", {});
    }) };
  }
}
const managers = new WeakMap<MiniAppWifiApi, WifiManager>();
export function lease(api: MiniAppWifiApi) {
  let manager = managers.get(api);
  if (!manager) { manager = new WifiManager(api); managers.set(api, manager); }
  return manager.acquire();
}
function point(raw: HostAccessPoint): WifiAccessPoint {
  const strength = raw.signalStrength;
  // Some hosts give signal strength as a quality percentage. Estimate dBm only on that scale.
  const rssi = raw.RSSI ?? (strength === undefined || !Number.isFinite(strength) || strength > 100
    ? undefined : strength < 0 ? strength : Math.round(strength / 2 - 100));
  const seen = raw.seenTimestampMs ?? raw.timestamp;
  return { ssid: raw.SSID, band: wifiBandFromFrequencyMhz(raw.frequency),
    ...(rssi !== undefined && Number.isFinite(rssi) && { rssiDbm: rssi }),
    ...(seen !== undefined && Number.isSafeInteger(seen) && seen >= 0 && { seenTimestampMs: seen }),
    ...(raw.BSSID !== undefined && { bssid: raw.BSSID }),
    ...(raw.security !== undefined && { security: raw.security }),
    ...(raw.secure !== undefined && { secure: raw.secure }),
    ...(raw.signalStrength !== undefined && { signalStrength: raw.signalStrength }),
    ...(raw.frequency !== undefined && { frequency: raw.frequency, frequencyMhz: raw.frequency }) };
}
function info(raw: HostAccessPoint): WifiHotspotInfo {
  return { ...point(raw), binding: { bindWifi: true, ...(raw.BSSID && { bssid: raw.BSSID }) }, ...(raw.gatewayIp && { gatewayIp: raw.gatewayIp }),
    ...(raw.localIp && { localIp: raw.localIp }) };
}
export async function current(api: MiniAppWifiApi, partialInfo?: boolean, requireInfo = false) {
  try {
    const response = await call(api, "getConnectedWifi", partialInfo === undefined ? {} : { partialInfo });
    if (requireInfo && !response?.wifi?.SSID) throw new UnsupportedError("Host did not expose the connected Wi-Fi identity");
    return response.wifi ? info(response.wifi) : null;
  } catch (error) {
    if (error instanceof DisconnectedError) return null;
    throw error;
  }
}
export class MiniAppWifiHotspot {
  private readonly pending = new Set<AbortController>();

  cancelConnect() {
    for (const join of this.pending) join.abort();
  }

  constructor(private config: MiniAppConfig = {}) {}

  async scan({ signal, timeoutMs = 30000 }: ReadOptions = {}): Promise<WifiAccessPoint[]> {
    const api = host(this.config);
    const platform = this.config.platform ?? api.getDeviceInfo?.().platform ?? api.getSystemInfoSync?.().platform;
    if (platform?.toLowerCase() === "ios") throw new UnsupportedError("iOS does not expose nearby Wi-Fi scans");
    const deadline = Date.now() + size(timeoutMs);
    check(signal, deadline);
    const radio = lease(api);
    let receive: ((event: WifiList) => void) | undefined;
    try {
      await bounded(() => radio.ready, signal, deadline);
      const points = await bounded(async () => {
        const list = new Promise<HostAccessPoint[]>(resolve => {
          receive = event => resolve(event.wifiList);
          api.onGetWifiList?.(receive);
        });
        const result = await call(api, "getWifiList", {});
        if (result?.wifiList) return result.wifiList;
        if (!api.onGetWifiList) throw new UnsupportedError("Wi-Fi list events are unavailable");
        return list;
      }, signal, deadline);
      return points.map(point);
    } finally {
      if (receive) api.offGetWifiList?.(receive);
      await release(radio, signal, deadline);
    }
  }
  async currentNetwork({ signal, timeoutMs = 30000 }: ReadOptions = {}): Promise<WifiHotspotInfo | null> {
    const api = host(this.config);
    const deadline = Date.now() + size(timeoutMs);
    check(signal, deadline);
    const radio = lease(api);
    try {
      await bounded(() => radio.ready, signal, deadline);
      return await bounded(() => current(api), signal, deadline);
    } finally { await release(radio, signal, deadline); }
  }
  async connect(config: WifiHotspotConfig): Promise<WifiHotspotSession> {
    const join = new AbortController();
    const signal = config.signal;
    const abort = () => join.abort(signal?.reason);
    if (signal?.aborted) abort();
    signal?.addEventListener("abort", abort, { once: true });
    this.pending.add(join);
    try {
      return await this.join({ ...config, signal: join.signal });
    } finally {
      this.pending.delete(join);
      signal?.removeEventListener("abort", abort);
    }
  }

  private async join({ ssid, security, passphrase, partialInfo, joinOnce, signal, timeoutMs = 30000 }: WifiHotspotConfig): Promise<WifiHotspotSession> {
    check(signal);
    if (joinOnce === false) throw new UnsupportedError("Host cannot request a persistent Wi-Fi configuration");
    if (security === "unsupported") throw new UnsupportedError("Unsupported Wi-Fi security");
    if (typeof ssid !== "string") {
      if (ssid.kind === "prefix") throw new UnsupportedError("The host requires an exact SSID");
      ssid = ssid.value;
    }
    if (!ssid) throw new InvalidArgumentError("A hotspot SSID is required");
    const api = host(this.config);
    const deadline = Date.now() + size(timeoutMs);
    check(signal, deadline);
    if (!api.startWifi || !api.stopWifi) throw new UnsupportedError("Host cannot manage Wi-Fi");
    const radio = lease(api);
    try {
      await bounded(() => radio.ready, signal, deadline);
      const result = await bounded(() => call(api, "connectWifi", { SSID: ssid, password: passphrase ?? "", ...(partialInfo !== undefined && { partialInfo }),
      }), signal, deadline);
      const network = result?.wifi ? info(result.wifi) : await bounded(() => current(api, partialInfo), signal, deadline);
      if (!network || (visibleSsid(network.ssid) && network.ssid !== ssid)) throw new DisconnectedError("Host did not confirm the requested hotspot");
      const watches = new HotspotStateWatches(api, network, partialInfo);
      return {
        info: network,
        watchState: options => watches.watch(options),
        close: () => { watches.close(); return radio.release(); },
      };
    } catch (error) { await release(radio, signal, deadline); throw error; }
  }
}
async function release(radio: ReturnType<typeof lease>, signal: AbortSignal | undefined, deadline: number) {
  const closing = radio.release();
  // Cleanup stays queued even if a stalled startWifi outlives the caller.
  void closing.catch(() => {});
  if (!signal?.aborted && Date.now() < deadline) await bounded(() => closing, signal, deadline);
}
