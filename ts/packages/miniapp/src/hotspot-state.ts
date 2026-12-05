import { DisconnectedError, type SignalOptions, UnsupportedError, readable,
  type WifiHotspotState } from "@allbluex/core";
import { call } from "./hotspot.js";
import type { HostAccessPoint, MiniAppWifiApi } from "./net-host.js";
import type { WifiHotspotInfo } from "./net-types.js";
import { bounded } from "./wait.js";

interface Listener {
  ticket: number;
  last?: WifiHotspotState;
  emit(state: WifiHotspotState): void;
  finish(): void;
  fail(error: unknown): void;
}

function identity(value?: string) {
  return value && !["<unknown ssid>", "00:00:00:00:00:00", "02:00:00:00:00:00"].includes(value.toLowerCase())
    ? value : undefined;
}

function classify(original: WifiHotspotInfo, current?: HostAccessPoint): WifiHotspotState {
  const ssid = identity(current?.SSID);
  const oldBssid = identity(original.bssid)?.toLowerCase();
  const bssid = identity(current?.BSSID)?.toLowerCase();
  if ((ssid && ssid !== original.ssid) || (oldBssid && bssid && oldBssid !== bssid) ||
      (original.localIp && current?.localIp && original.localIp !== current.localIp)) return "lost";
  if (!ssid || !identity(original.ssid) || (oldBssid && !bssid) ||
      (original.localIp && !current?.localIp)) return "unknown";
  return "connected";
}

export class HotspotStateWatches {
  private readonly listeners = new Set<Listener>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private observing: AbortController | undefined;
  private listening = false;
  private ticket = 0;
  private closed = false;
  private lost = false;

  constructor(private api: MiniAppWifiApi, private original: WifiHotspotInfo, private partialInfo?: boolean) {}

  watch({ signal }: SignalOptions = {}) {
    let stop = () => {};
    return readable<WifiHotspotState>(events => {
      if (this.closed || signal?.aborted) { events.close(); return; }
      if (!this.api.getConnectedWifi) {
        events.error(new UnsupportedError("The MiniApp host does not expose a connected Wi-Fi read"));
        return;
      }
      if (this.lost) { events.enqueue("lost"); events.close(); return; }
      const listener: Listener = {
        ticket: ++this.ticket,
        emit: value => events.enqueue(value),
        finish: () => { stop(); events.close(); },
        fail: error => { stop(); events.error(error); },
      };
      stop = () => {
        signal?.removeEventListener("abort", listener.finish);
        this.listeners.delete(listener);
        if (!this.listeners.size) this.idle();
      };
      signal?.addEventListener("abort", listener.finish, { once: true });
      this.listeners.add(listener);
      if (!this.listening && this.api.onWifiConnected && this.api.offWifiConnected) {
        try {
          this.api.onWifiConnected(this.refresh);
          this.listening = true;
        } catch { /* The bounded read works without host events. */ }
      }
      this.schedule(0);
    }, () => stop());
  }

  close() {
    this.closed = true;
    for (const listener of this.listeners) listener.finish();
  }

  private idle() {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.observing?.abort();
    if (this.listening) {
      this.listening = false;
      try { this.api.offWifiConnected?.(this.refresh); } catch { /* Host listener cleanup is best effort. */ }
    }
  }

  private refresh = () => {
    this.ticket++;
    this.schedule(0);
  };

  private schedule(ms: number) {
    if (this.observing || !this.listeners.size) return;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => { void this.observe(); }, ms);
  }

  private async observe() {
    this.timer = undefined;
    const controller = new AbortController();
    const ticket = this.ticket;
    this.observing = controller;
    let state: WifiHotspotState = "unknown";
    try {
      const row = await bounded(() => call(this.api, "getConnectedWifi",
        this.partialInfo === undefined ? {} : { partialInfo: this.partialInfo }),
      controller.signal, Date.now() + 5000);
      state = classify(this.original, row?.wifi);
    } catch (error) {
      if (!controller.signal.aborted) {
        if (error instanceof DisconnectedError) state = "lost";
        if (error instanceof UnsupportedError) {
          for (const listener of this.listeners) listener.fail(error);
        }
      }
    }
    this.observing = undefined;
    if (!controller.signal.aborted) {
      this.lost = state === "lost";
      for (const listener of this.listeners) {
        if ((this.lost || listener.ticket <= ticket) && state !== listener.last) {
          listener.last = state;
          listener.emit(state);
        }
        if (this.lost) listener.finish();
      }
    }
    this.schedule(ticket === this.ticket ? 500 : 0);
  }
}
