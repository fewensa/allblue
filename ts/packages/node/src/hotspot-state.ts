import { hotspotStateStream, UnsupportedError, type SignalOptions, type HotspotStateEvents } from "@allbluex/core";
import { addon, translate, type Handle } from "./binding.js";

const states = ["connected", "unknown", "lost"] as const;

export class WifiStateWatches {
  private readonly watches = new Map<Handle, HotspotStateEvents>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private closed = false;

  constructor(private session: Handle) {}

  watch({ signal }: SignalOptions = {}) {
    return hotspotStateStream(signal, () => this.closed, sink => {
      const native = addon();
      if (!native.wifiWatchState) throw new UnsupportedError("Native hotspot state observation is unavailable");
      let token: Handle;
      try { token = native.wifiWatchState(this.session); }
      catch (error) { throw translate(error); }
      this.watches.set(token, sink);
      this.timer ??= setTimeout(() => this.drain(), 0);
      return () => {
        this.watches.delete(token);
        native.wifiStateStop(token);
        if (!this.watches.size) {
          clearTimeout(this.timer);
          this.timer = undefined;
        }
      };
    });
  }

  close() {
    this.closed = true;
    for (const sink of this.watches.values()) sink.discard();
  }

  private drain() {
    this.timer = undefined;
    for (const [token, sink] of this.watches) {
      try {
        for (;;) {
          const value = addon().wifiStateNext(token);
          if (value === undefined) break;
          if (value === null) { sink.finish(); break; }
          const state = states[value];
          if (state === undefined) throw new RangeError("Invalid native hotspot state");
          sink.push(state);
          if (!this.watches.has(token)) break;
        }
      } catch (error) { sink.fail(translate(error)); }
    }
    if (this.watches.size) this.timer ??= setTimeout(() => this.drain(), 25);
  }
}
