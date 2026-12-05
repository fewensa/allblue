import { UnsupportedError, type SignalOptions, type WifiHotspotState } from "@allbluex/core";
import { addon, type Handle } from "./binding.js";
import { stream, type Subscription } from "./stream.js";

const states = ["connected", "unknown", "lost"] as const;

export class WifiStateWatches {
  private readonly watches = new Map<Handle, Subscription<WifiHotspotState>>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private closed = false;

  constructor(private session: Handle) {}

  watch({ signal }: SignalOptions = {}) {
    return stream<WifiHotspotState>(signal, async sink => {
      if (this.closed) { sink.finish(); return () => {}; }
      const native = addon();
      if (!native.wifiWatchState) throw new UnsupportedError("Native hotspot state observation is unavailable");
      const token = native.wifiWatchState(this.session);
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
    for (const sink of this.watches.values()) sink.finish();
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
          if (sink.done) break;
        }
      } catch (error) { sink.fail(error); }
    }
    if (this.watches.size) this.timer ??= setTimeout(() => this.drain(), 25);
  }
}
