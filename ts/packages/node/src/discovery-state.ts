import { transports, type SignalOptions, type Transport } from "@allbluex/core";
import { addon, translate } from "./binding.js";
import { stream } from "./stream.js";

export function discoveryState(load: () => Promise<void>) {
  return {
    async isDiscovering(transport: Transport = "all") {
      await load();
      try { return addon().discoveryCurrent(transports[transport]); }
      catch (error) { throw translate(error); }
    },
    watchDiscoveryState(transport: Transport = "all", { signal }: SignalOptions = {}) {
      return stream<boolean>(signal, async sink => {
        await load();
        if (sink.done) return () => {};
        const api = addon();
        const token = api.discoveryObserve(transports[transport], value => {
          if (sink.done) return;
          if (value instanceof Error) sink.fail(value);
          else sink.push(value);
        });
        return () => api.discoveryStop(token);
      });
    },
  };
}
