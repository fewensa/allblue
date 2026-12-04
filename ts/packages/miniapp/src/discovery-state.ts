import { UnsupportedError, type SignalOptions, type Transport } from "@allbluex/core";
import { host, type MiniAppApi, type MiniAppConfig } from "./host.js";
import { supportsLocalDiscovery } from "./net-mdns.js";
import { readable } from "./streams.js";

type Source = "ble" | "net";
type Selector = Source | "all";

function supported(api: MiniAppApi, transport: Transport): asserts transport is Selector {
  const ble = !!(api.openBluetoothAdapter && api.startBluetoothDevicesDiscovery &&
    api.stopBluetoothDevicesDiscovery && api.onBluetoothDeviceFound);
  const net = !!(api.createTCPSocket || api.createUDPSocket || supportsLocalDiscovery(api));
  if ((transport === "all" && (ble || net)) || (transport === "ble" && ble) || (transport === "net" && net)) return;
  throw new UnsupportedError(`Mini-program host lacks ${transport} discovery`);
}

class Activity {
  private running = { ble: 0, net: 0 };
  private observers = new Set<() => void>();

  current(transport: Selector) {
    return transport === "all" ? this.running.ble + this.running.net > 0 : this.running[transport] > 0;
  }
  begin(source: Source) {
    this.running[source]++;
    this.observers.forEach(update => update());
    let ended = false;
    return () => {
      if (ended) return;
      ended = true;
      this.running[source]--;
      this.observers.forEach(update => update());
    };
  }
  watch(transport: Selector, signal?: AbortSignal) {
    let detach = () => {};
    return readable<boolean>(sink => {
      if (signal?.aborted) return sink.close();
      let previous: boolean | undefined;
      const update = () => {
        const value = this.current(transport);
        if (value !== previous) { previous = value; sink.enqueue(value); }
      };
      const abort = () => { detach(); sink.close(); };
      detach = () => {
        this.observers.delete(update);
        signal?.removeEventListener("abort", abort);
      };
      this.observers.add(update);
      signal?.addEventListener("abort", abort);
      update();
    }, () => detach());
  }
}
const hosts = new WeakMap<MiniAppApi, Activity>();
export function activity(api: MiniAppApi) {
  let state = hosts.get(api);
  if (!state) { state = new Activity(); hosts.set(api, state); }
  return state;
}
export { supported as requireDiscovery };
export function discoveryState(config: () => MiniAppConfig) {
  return {
    isDiscovering(transport: Transport = "all") {
      const api = host(config());
      supported(api, transport);
      return activity(api).current(transport);
    },
    watchDiscoveryState(transport: Transport = "all", { signal }: SignalOptions = {}) {
      const api = host(config());
      supported(api, transport);
      return activity(api).watch(transport, signal);
    },
  };
}
