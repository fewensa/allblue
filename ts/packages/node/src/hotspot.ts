import type { ReadOptions, WifiHotspotConfig, WifiHotspotSession } from "@allbluex/core";
import { addon, nativeCall, Op } from "./binding.js";
import { load } from "./entry.js";
import { abortable } from "./abort.js";

export const WifiHotspot = {
  scan({ timeoutMs = 30000, signal }: ReadOptions = {}) {
    return abortable(signal, async () => {
      await load();
      signal?.throwIfAborted();
      return nativeCall(() => addon().run(Op.WifiScan, null, timeoutMs, 0));
    });
  },
  async currentNetwork() {
    await load();
    return nativeCall(() => addon().run(Op.WifiCurrent, null, null, 0));
  },
  connect(config: WifiHotspotConfig): Promise<WifiHotspotSession> {
    return abortable(config.signal, async () => {
      await load();
      config.signal?.throwIfAborted();
      const ssid = typeof config.ssid === "string" ? { kind: "exact", value: config.ssid } : config.ssid;
      const { handle, info } = await nativeCall(() => addon().run(Op.WifiConnect, null, {
        ssid: ssid.value, matchPrefix: +(ssid.kind === "prefix"), persistent: +(config.joinOnce === false),
        security: ["open", "wpa2Personal", "wpa3Personal"].indexOf(config.security ?? "open"),
        passphrase: config.passphrase, timeoutMs: config.timeoutMs,
      }, 0));
      let closing: Promise<void> | undefined;
      return { info, close: () => closing ??= nativeCall(() => addon().run(Op.WifiClose, null, handle, 0)) };
    }, undefined, session => session.close());
  },
};
