import { transports, UnsupportedError, type ALLBlueDevice, type DeviceOptions, type Transport } from "@allbluex/core";
import { addon } from "./binding.js";
import { toDevice } from "./device.js";
import type { Subscription } from "./stream.js";

export async function interactiveDiscovery(
  sink: Subscription<ALLBlueDevice>,
  transport: Transport,
  filter: DeviceOptions["filter"],
) {
  const api = addon();
  const control = api.openToken(null);
  if (!control) throw new UnsupportedError("Native interactive discovery is unavailable");
  const cancel = () => api.cancelOpen(control);
  sink.signal.addEventListener("abort", cancel, { once: true });
  let watcher: Awaited<ReturnType<typeof api.startQueuedDiscovery>>;
  try {
    if (sink.done) return () => {};
    watcher = await api.startQueuedDiscovery(transports[transport], control);
  } finally { sink.signal.removeEventListener("abort", cancel); }
  if (sink.done) {
    api.closeQueuedDiscovery(watcher);
    return () => {};
  }

  let timer: ReturnType<typeof setTimeout>;
  function poll() {
    try {
      while (!sink.done) {
        const raw = api.nextQueuedDiscovery(watcher);
        if (raw === null) { sink.finish(); return; }
        if (raw === undefined) { timer = setTimeout(poll, 25); return; }
        const device = toDevice(raw);
        if (filter?.(device) ?? true) sink.push(device);
      }
    } catch (error) { sink.fail(error); }
  }
  poll();
  return () => {
    clearTimeout(timer);
    api.closeQueuedDiscovery(watcher);
  };
}
