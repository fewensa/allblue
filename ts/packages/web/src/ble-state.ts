import type { BleAdapterState, SignalOptions } from "@allbluex/core";
import { getWebNavigator } from "./web_types.js";

async function permission() {
  try {
    return await globalThis.navigator?.permissions?.query({ name: "bluetooth" as PermissionName });
  } catch {
    // Browsers may implement Web Bluetooth without its Permissions descriptor.
    return undefined;
  }
}
function state(status?: PermissionStatus): BleAdapterState {
  if (status?.state === "denied") return "unauthorized";
  return getWebNavigator().bluetooth ? "unknown" : "unsupported";
}
export const webBleState = {
  async adapterState(): Promise<BleAdapterState> {
    return state(await permission());
  },
  watchAdapterState({ signal }: SignalOptions = {}) {
    let detach = () => {};
    return new ReadableStream<BleAdapterState>({
      start(sink) {
        if (signal?.aborted) return sink.close();
        let closed = false;
        let status: PermissionStatus | undefined;
        let previous: BleAdapterState | undefined;
        const update = () => {
          const value = state(status);
          if (!closed && value !== previous) { previous = value; sink.enqueue(value); }
        };
        const stop = () => { detach(); sink.close(); };
        detach = () => {
          closed = true;
          signal?.removeEventListener("abort", stop);
          status?.removeEventListener("change", update);
        };
        signal?.addEventListener("abort", stop);
        void permission().then(result => {
          if (closed) return;
          status = result;
          status?.addEventListener("change", update);
          update();
          if (!status) stop();
        }).catch(error => {
          if (!closed) { detach(); sink.error(error); }
        });
      },
      cancel() { detach(); },
    });
  },
};
