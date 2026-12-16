import { UnsupportedError, type BleAdapterState, type SignalOptions } from "@allbluex/core";
import { call, host, type AdapterAvailability, type MiniAppBleApi, type MiniAppConfig } from "./host.js";
import { readable } from "./streams.js";

function observed(api: MiniAppBleApi, available?: boolean): BleAdapterState {
  if (api.getAppAuthorizeSetting?.().bluetoothAuthorized === "denied") return "unauthorized";
  const powered = api.getSystemSetting?.().bluetoothEnabled;
  if (typeof powered === "boolean") return powered ? "on" : "off";
  // A disabled, unauthorized or uninitialized adapter can all report unavailable.
  return available === true ? "on" : "unknown";
}

async function snapshot(api: MiniAppBleApi): Promise<BleAdapterState> {
  const state = observed(api);
  if (state !== "unknown") return state;
  if (!api.getBluetoothAdapterState) return api.openBluetoothAdapter ? "unknown" : "unsupported";
  try {
    return observed(api, (await call(api, "getBluetoothAdapterState", {})).available);
  } catch {
    return observed(api);
  }
}

export function bleState(config: () => MiniAppConfig) {
  function current() {
    try { return host(config()); } catch (error) {
      if (!(error instanceof UnsupportedError)) throw error;
    }
  }
  return {
    async adapterState(): Promise<BleAdapterState> {
      const api = current();
      return api ? snapshot(api) : "unsupported";
    },
    watchAdapterState({ signal }: SignalOptions = {}) {
      let detach = () => {};
      return readable<BleAdapterState>(sink => {
        if (signal?.aborted) return sink.close();
        const api = current();
        if (!api) { sink.enqueue("unsupported"); return sink.close(); }
        let closed = false;
        let last: BleAdapterState | undefined;
        function publish(state: BleAdapterState) {
          if (!closed && last !== state) { last = state; sink.enqueue(state); }
        }
        const update = (event: AdapterAvailability) => publish(observed(api, event.available));
        const watching = !!(api.onBluetoothAdapterStateChange && api.offBluetoothAdapterStateChange);
        const stop = () => { detach(); sink.close(); };
        detach = () => {
          if (closed) return;
          closed = true;
          signal?.removeEventListener("abort", stop);
          if (watching) api.offBluetoothAdapterStateChange!(update);
        };
        signal?.addEventListener("abort", stop);
        try {
          if (watching) api.onBluetoothAdapterStateChange!(update);
        } catch (error) { detach(); sink.error(error); return; }
        void snapshot(api).then(initial => {
          if (closed) return;
          if (last === undefined) publish(initial);
          if (!watching) stop();
        }, error => { if (!closed) { detach(); sink.error(error); } });
      }, () => detach());
    },
  };
}
