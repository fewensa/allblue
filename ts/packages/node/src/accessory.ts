import type { ClassicAccessories } from "@allbluex/core";
import { addon, nativeCall } from "./binding.js";
import { toDevice } from "./device.js";
import { stream } from "./stream.js";

export function classicAccessories(load: () => Promise<void>): ClassicAccessories {
  return {
    async showAccessoryPicker({ timeoutMs = 60_000 } = {}) {
      await load();
      await nativeCall(() => addon().accessoryStart(false, timeoutMs));
    },
    watchAccessories({ signal } = {}) {
      return stream(signal, async sink => {
        await load();
        if (sink.done) return () => {};
        const token = await nativeCall(() => addon().accessoryStart(true, 0));
        const poll = setInterval(() => {
          try {
            for (let i = 0; i < 32 && !sink.done; i++) {
              const event = addon().accessoryNext(token);
              if (!event) break;
              sink.push({ attached: event.attached, device: toDevice(event.device) });
            }
          } catch (e) { sink.fail(e); }
        }, 20);
        return () => { clearInterval(poll); addon().accessoryClose(token); };
      });
    },
  };
}
