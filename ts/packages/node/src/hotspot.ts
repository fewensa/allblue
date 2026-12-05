import { throwIfAborted, UnsupportedError, abortable } from "@allbluex/core";
import type { ReadOptions, WifiHotspotConfig, WifiHotspotSession } from "@allbluex/core";
import { addon, nativeCall, Op } from "./binding.js";
import { load } from "./entry.js";

import { nativeWifi } from "./endpoint.js";
import { WifiStateWatches } from "./hotspot-state.js";

const pending = new Set<AbortController>();
export const WifiHotspot = {
  cancelConnect() {
    for (const join of pending) join.abort();
  },
  scan({ timeoutMs = 30000, signal }: ReadOptions = {}) {
    return abortable(signal, async () => {
      await load();
      throwIfAborted(signal);
      return nativeCall(() => addon().run(Op.WifiScan, null, timeoutMs, 0));
    });
  },
  async currentNetwork() {
    await load();
    return nativeCall(() => addon().run(Op.WifiCurrent, null, null, 0));
  },
  async connect(config: WifiHotspotConfig): Promise<WifiHotspotSession> {
    throwIfAborted(config.signal);
    if (config.security === "unsupported") throw new UnsupportedError("Unsupported Wi-Fi security");
    const join = new AbortController();
    const signal = config.signal ? AbortSignal.any([join.signal, config.signal]) : join.signal;
    let token: object | undefined;
    pending.add(join);
    try {
      return await abortable(signal, async () => {
        await load();
        throwIfAborted(signal);
        token = addon().wifiToken();
        const { handle, info } = await nativeCall(() => addon().run(Op.WifiConnect, null, nativeWifi(config, token), 0));
        let closing: Promise<void> | undefined;
        const watches = new WifiStateWatches(handle);
        return {
          info,
          watchState: options => watches.watch(options),
          close: () => {
            watches.close();
            return closing ??= nativeCall(() => addon().run(Op.WifiClose, null, handle, 0));
          },
        };
      }, () => { if (token) addon().wifiCancel(token); }, session => session.close());
    } finally { pending.delete(join); }
  },
};
