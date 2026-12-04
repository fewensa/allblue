import { InvalidArgumentError, UnsupportedError, type AccessOptions, type WifiHotspotConfig } from "@allbluex/core";
import { acquireHotspot, type HotspotOpen } from "./hotspot-lease.js";
import { NetChannel } from "./net-channel.js";
import type { MiniAppWifiApi, WifiSocketBinding } from "./net-host.js";
import { bounded, check } from "./wait.js";

export function validateWifi(wifi: WifiHotspotConfig | undefined, bind: unknown, bindWifi?: boolean) {
  if (wifi && (bind !== undefined || bindWifi !== undefined)) {
    throw new InvalidArgumentError("Supply either wifi or an explicit socket binding");
  }
}

export abstract class HotspotSocket extends NetChannel {
  private releasing?: Promise<void>;
  protected async associate(api: MiniAppWifiApi, config: WifiHotspotConfig, options: AccessOptions & { hotspotOpen?: HotspotOpen }, deadline: number) {
    const controller = new AbortController();
    const signals = [options.signal, config.signal].filter((s): s is AbortSignal => s !== undefined);
    const cancel = () => controller.abort(signals.find(s => s.aborted)?.reason);
    for (const signal of signals) {
      if (signal.aborted) cancel();
      else signal.addEventListener("abort", cancel, { once: true });
    }
    const dispose = () => { for (const s of signals) s.removeEventListener("abort", cancel); };
    let acquiring = true;
    this.onTerminal(() => { if (acquiring) controller.abort(); });
    try {
      const session = await acquireHotspot(api, config, !!options.interactive, () => this.networkLost(), controller.signal, deadline, options.hotspotOpen);
      acquiring = false;
      this.onTerminal(() => {
        this.releasing = session.close();
        void this.releasing.catch(() => {});
      });
      return { session, signal: controller.signal, dispose };
    } catch (error) {
      dispose();
      throw error;
    }
  }
  protected async bindSelected(socket: WifiSocketBinding, bssid: string | undefined, deadline: number, signal: AbortSignal) {
    if (!socket.bindWifi || !socket.onBindWifi || !socket.offBindWifi || !bssid) {
      throw new UnsupportedError("Host cannot confirm this socket's BSSID binding");
    }
    check(signal, deadline);
    let listener: (() => void) | undefined;
    try {
      await bounded(() => this.whileOpen(() => new Promise<void>((resolve, reject) => {
        socket.onBindWifi!(listener = resolve);
        // The event witnesses the binding. A successful command can precede that event.
        socket.bindWifi!({ BSSID: bssid })?.then(undefined, reject);
      })), signal, deadline);
    } finally { if (listener) socket.offBindWifi(listener); }
  }
  override async close() {
    try { await super.close(); }
    finally { await this.releasing; }
  }
}
