import { DisconnectedError, type SignalOptions, UnsupportedError, hotspotStateStream,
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
  discard(): void;
  fail(error: unknown): void;
}

export function visibleSsid(value?: string) {
  return value && value.toLowerCase() !== "<unknown ssid>" ? value : undefined;
}

function bssid(value?: string) {
  const identity = value?.toLowerCase();
  return identity && !["00:00:00:00:00:00", "02:00:00:00:00:00"].includes(identity) ? identity : undefined;
}

function classify(original: WifiHotspotInfo, current?: HostAccessPoint): WifiHotspotState {
  const oldSsid = visibleSsid(original.ssid);
  const currentSsid = visibleSsid(current?.SSID);
  const oldBssid = bssid(original.bssid);
  const currentBssid = bssid(current?.BSSID);
  if ((oldSsid && currentSsid && currentSsid !== oldSsid) || (oldBssid && currentBssid && oldBssid !== currentBssid) ||
      (original.localIp && current?.localIp && original.localIp !== current.localIp)) return "lost";
  if (!currentSsid || !oldSsid || (oldBssid && !currentBssid) ||
      (original.localIp && !current?.localIp)) return "unknown";
  return "connected";
}

// A Wi-Fi read may report no association. Other disconnect-like host errors
// (bridge closed, connection reset, and socket errors) do not describe the radio.
function explicitlyDisconnected(message: string) {
  return /^(?:getConnectedWifi:fail\s+)?(?:no (?:wi-fi |wifi )?(?:network )?(?:is )?connected|(?:wi-fi |wifi )?(?:network )?(?:is )?not connected)[.!]?$/i.test(message.trim());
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
    return hotspotStateStream(signal, () => this.closed, events => {
      if (!this.api.getConnectedWifi) {
        throw new UnsupportedError("The MiniApp host does not expose a connected Wi-Fi read");
      }
      if (this.lost) { events.push("lost"); events.finish(); return () => {}; }
      const listener: Listener = {
        ticket: ++this.ticket,
        emit: events.push,
        finish: events.finish,
        discard: events.discard,
        fail: events.fail,
      };
      this.listeners.add(listener);
      if (!this.listening && this.api.onWifiConnected && this.api.offWifiConnected) {
        try {
          this.api.onWifiConnected(this.refresh);
          this.listening = true;
        } catch { /* The bounded read works without host events. */ }
      }
      this.schedule(0);
      return () => {
        this.listeners.delete(listener);
        if (!this.listeners.size) this.idle();
      };
    });
  }

  close() {
    this.closed = true;
    for (const listener of this.listeners) listener.discard();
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
      state = row?.connected === false ? "lost" : classify(this.original, row?.wifi);
    } catch (error) {
      if (!controller.signal.aborted) {
        if (error instanceof DisconnectedError && explicitlyDisconnected(error.message)) state = "lost";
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
