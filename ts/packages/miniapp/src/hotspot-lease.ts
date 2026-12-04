import { BusyError, DisconnectedError, InvalidArgumentError, PermissionError, UnsupportedError,
  type WifiHotspotConfig, type WifiHotspotInfo } from "@allbluex/core";
import { call, current, lease } from "./hotspot.js";
import type { MiniAppWifiApi } from "./net-host.js";
import { size } from "./ring.js";
import { bounded, check } from "./wait.js";

const active = new WeakMap<MiniAppWifiApi, Association>();

function exact(config: WifiHotspotConfig) {
  const match = config.ssid;
  if (typeof match !== "string" && match.kind !== "exact") throw new UnsupportedError("Host requires an exact SSID");
  const ssid = typeof match === "string" ? match : match.value;
  if (!ssid) throw new InvalidArgumentError("A hotspot SSID is required");
  if (config.security === "unsupported") throw new UnsupportedError("Unsupported Wi-Fi security");
  if (config.joinOnce === false) throw new UnsupportedError("Host cannot request a persistent Wi-Fi configuration");
  return ssid;
}

class Association {
  readonly users = new Set<() => void>();
  readonly ready: Promise<WifiHotspotInfo>;
  private readonly radio: ReturnType<typeof lease>;
  private checking?: Promise<WifiHotspotInfo>;
  private timer?: ReturnType<typeof setInterval>;
  private lost = false;
  closing?: Promise<void>;
  settled?: Promise<void>;

  constructor(private api: MiniAppWifiApi, private config: WifiHotspotConfig, readonly ssid: string, interactive: boolean) {
    this.radio = lease(api);
    this.ready = this.prepare(interactive);
  }
  compatible(config: WifiHotspotConfig, ssid: string) {
    return ssid === this.ssid && this.config.passphrase === config.passphrase &&
      this.config.security === config.security && !!this.config.partialInfo === !!config.partialInfo;
  }
  private async prepare(interactive: boolean) {
    await this.radio.ready;
    if (this.closing) throw new DisconnectedError("Hotspot request released");
    let network = await current(this.api, this.config.partialInfo, true);
    if (network?.ssid !== this.ssid) {
      if (!interactive) throw new PermissionError("Wi-Fi association requires an interactive open");
      if (this.closing) throw new DisconnectedError("Hotspot request released");
      await call(this.api, "connectWifi", { SSID: this.ssid, password: this.config.passphrase ?? "",
        ...(this.config.partialInfo !== undefined && { partialInfo: this.config.partialInfo }) });
      network = await current(this.api, this.config.partialInfo, true);
    }
    if (network && this.config.security && network.security && network.security !== this.config.security)
      throw new PermissionError("Host reported a different Wi-Fi security mode");
    if (network?.ssid !== this.ssid) throw new DisconnectedError("Host did not confirm the requested hotspot");
    if (this.closing) throw new DisconnectedError("Hotspot request released");
    if (this.api.offWifiConnected) this.api.onWifiConnected?.(this.changed);
    this.timer = setInterval(this.changed, 1000);
    return network;
  }
  private changed = () => {
    if (!this.closing && !this.lost) void this.verify().catch(() => {});
  };
  verify() {
    this.checking ??= this.observe().finally(() => { delete this.checking; });
    return this.checking;
  }
  private async observe() {
    const original = await this.ready;
    const observed = await current(this.api, this.config.partialInfo, true);
    if (observed && original.bssid && !observed.bssid) throw new UnsupportedError("Connected BSSID is hidden");
    if (!observed || observed.ssid !== original.ssid ||
        (original.bssid && observed.bssid?.toLowerCase() !== original.bssid.toLowerCase())) {
      this.lost = true;
      for (const notify of [...this.users]) notify();
    }
    if (this.lost || this.closing || !observed) throw new DisconnectedError("Selected hotspot lost");
    return observed;
  }
  release(notify: () => void) {
    this.users.delete(notify);
    if (this.users.size) return Promise.resolve();
    if (!this.closing) {
      clearInterval(this.timer);
      this.api.offWifiConnected?.(this.changed);
      this.closing = this.radio.release();
      // A late connectWifi callback must settle before another join uses this radio.
      this.settled = Promise.allSettled([this.ready, this.closing]).then(() => {
        if (active.get(this.api) === this) active.delete(this.api);
      });
    }
    return this.closing;
  }
}

/** Holds the prepared association across socket attempts, including the retry delay. */
export class HotspotOpen {
  private release?: () => Promise<void>;
  private closed = false;
  retain(owner: Association) {
    if (this.closed || this.release) return;
    const pending = () => {};
    owner.users.add(pending);
    this.release = () => owner.release(pending);
  }
  async close() {
    this.closed = true;
    await this.release?.();
  }
}

export async function acquireHotspot(api: MiniAppWifiApi, cfg: WifiHotspotConfig, interactive: boolean,
  notify: () => void, signal: AbortSignal, deadline: number, pending?: HotspotOpen) {
  const ssid = exact(cfg);
  deadline = Math.min(deadline, Date.now() + size(cfg.timeoutMs ?? 30000));
  check(signal, deadline);
  if (!api.startWifi || !api.stopWifi || !api.getConnectedWifi) throw new UnsupportedError("Host cannot manage or verify Wi-Fi");
  let session = active.get(api);
  while (session?.settled) {
    const settled = session.settled;
    await bounded(() => settled, signal, deadline);
    session = active.get(api);
  }
  if (session && !session.compatible(cfg, ssid)) throw new BusyError("A different hotspot request is active");
  if (!session) {
    session = new Association(api, { ...cfg }, ssid, interactive);
    active.set(api, session);
  }
  const owner = session;
  owner.users.add(notify);
  const close = () => owner.release(notify);
  try {
    const info = await bounded(() => owner.verify(), signal, deadline);
    pending?.retain(owner);
    return { info, verify: () => bounded(() => owner.verify(), signal, deadline), close };
  } catch (error) {
    void close().catch(() => {});
    throw error;
  }
}
