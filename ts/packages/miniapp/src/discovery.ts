import { AccessRequest, deviceText, UnsupportedError, type ALLBlueDevice, type DeviceDetail, type DeviceOptions } from "@allbluex/core";
import { adapter, call, type MiniAppBleApi, type MiniAppConfig, type RawDevice } from "./host.js";
import { requireMiniAppAccess } from "./access.js";
import { activity, requireDiscovery } from "./discovery-state.js";
import { readable } from "./streams.js";
import { bounded } from "./wait.js";

export interface MiniAppDevice extends ALLBlueDevice {
  readonly detail: Extract<DeviceDetail, { kind: "ble" }> & { readonly advertisedServices: readonly string[] };
  readonly deviceId: string;
  readonly macAddress?: string;
}
function device(raw: RawDevice): MiniAppDevice | undefined {
  const localName = deviceText(raw.localName);
  const ad = new Uint8Array(raw.advertisData ?? new ArrayBuffer(0));
  const hex = ad.length >= 8 ? Array.from(ad.subarray(2, 8), b => b.toString(16).padStart(2, "0")).join("")
    : /^(?:[\da-f]{12}|(?:[\da-f]{2}:){5}[\da-f]{2})$/i.test(raw.deviceId) ? raw.deviceId.replace(/:/g, "") : "";
  const macAddress = hex.toUpperCase().match(/../g)?.join(":");
  const advertisedServices = [...(raw.advertisServiceUUIDs ?? [])];
  const address = raw.address ?? (/^(?:[\da-f]{2}:){5}[\da-f]{2}$/i.test(raw.deviceId) ? raw.deviceId : undefined);
  if ([raw.deviceId, address, ...advertisedServices, ...Object.keys(raw.serviceData ?? {})]
    .some(id => id?.includes("\0"))) return;
  const legacyRecord = ad.length < 2 ? [] : [{ companyId: ad[0] | ad[1] << 8, data: ad.slice(2) }];
  const manufacturerData = raw.manufacturerData?.map(({ companyId, data }) =>
    ({ companyId, data: new Uint8Array(data).slice() })) ?? legacyRecord;
  const detail = {
    kind: "ble" as const, rssi: raw.RSSI ?? 0, connectable: raw.connectable ?? true,
    serviceUuids: advertisedServices, advertisedServices,
    manufacturerData,
    ...(localName !== undefined && { localName }),
    ...(address !== undefined && { address }),
    ...(raw.txPowerLevel !== undefined && { txPowerDbm: raw.txPowerLevel }),
    ...(raw.serviceData && { serviceData: Object.fromEntries(Object.entries(raw.serviceData)
      .map(([id, data]) => [id, new Uint8Array(data).slice()])) }),
  };
  return {
    id: raw.deviceId, deviceId: raw.deviceId, ...(macAddress && { macAddress }),
    name: deviceText(raw.name) ?? localName ?? null, transport: "ble", detail,
    toEndpoint: () => ({ transport: "ble", deviceId: raw.deviceId }),
  };
}
function ble(options?: DeviceOptions) {
  return !options?.transport || options.transport === "ble" || options.transport === "all";
}
export async function devices(api: MiniAppBleApi, options?: DeviceOptions) {
  if (!ble(options)) return [];
  const [connected, known] = await bounded(() => Promise.all([
    api.getConnectedBluetoothDevices && call(api, "getConnectedBluetoothDevices", { services: [] }),
    api.getBluetoothDevices && call(api, "getBluetoothDevices", {}),
  ]), options?.signal);
  const found = new Map<string, MiniAppDevice>();
  for (const row of [...(connected?.devices ?? []), ...(known?.devices ?? [])]) {
    const d = device(row);
    if (d) found.set(d.id, d);
  }
  return [...found.values()].filter(d => !options?.filter || options.filter(d));
}

type Subscriber = { found(rows: RawDevice[]): void; end(error?: unknown): void };
class Scan {
  readonly subscribers = new Set<Subscriber>();
  private queue = Promise.resolve();
  private finish: (() => void) | undefined;
  private stopPending = false;
  private detach = () => {};
  constructor(private api: MiniAppBleApi) {}
  private schedule(op: () => Promise<void>) {
    const next = this.queue.then(op);
    this.queue = next.catch(() => {});
    return next;
  }
  add(sub: Subscriber) {
    this.subscribers.add(sub);
    return this.schedule(async () => {
      if (!this.subscribers.has(sub) || this.finish) return;
      try {
        requireDiscovery(this.api, "ble");
        if (this.stopPending) await this.stop();
        await adapter(this.api);
        if (!this.subscribers.has(sub)) return;
        // A host can retain callbacks after stop. Each generation owns its listener.
        let live = true;
        const receive = (event: { devices: RawDevice[] }) => {
          if (live) for (const subscriber of this.subscribers) subscriber.found(event.devices);
        };
        const stopped = (event: { discovering?: boolean }) => {
          if (!live || event.discovering !== false) return;
          this.detach();
          this.finish?.();
          this.finish = undefined;
          for (const subscriber of this.subscribers) subscriber.end();
        };
        this.detach = () => {
          if (!live) return;
          live = false;
          this.api.offBluetoothDeviceFound?.(receive);
          this.api.offBluetoothAdapterStateChange?.(stopped);
        };
        this.api.onBluetoothDeviceFound!(receive);
        this.api.onBluetoothAdapterStateChange?.(stopped);
        await call(this.api, "startBluetoothDevicesDiscovery", { allowDuplicatesKey: false, interval: 0, services: [] });
        if (live) this.finish = activity(this.api).begin("ble");
      } catch (error) {
        this.detach();
        for (const subscriber of this.subscribers) subscriber.end(error);
      }
    });
  }
  remove(sub: Subscriber) {
    this.subscribers.delete(sub);
    return this.schedule(async () => { if (!this.subscribers.size) await this.stop(); });
  }
  beforeConnect() {
    const stopping = this.schedule(() => this.stop());
    for (const sub of this.subscribers) sub.end();
    return stopping;
  }
  private async stop() {
    this.detach();
    if (!this.finish && !this.stopPending) return;
    this.stopPending = true;
    try {
      await call(this.api, "stopBluetoothDevicesDiscovery", {});
      this.stopPending = false;
    } finally {
      this.finish?.();
      this.finish = undefined;
    }
  }
}
const scans = new WeakMap<MiniAppBleApi, Scan>();
export function scan(api: MiniAppBleApi) {
  let instance = scans.get(api);
  if (!instance) { instance = new Scan(api); scans.set(api, instance); }
  return instance;
}
export function discover(api: MiniAppBleApi, config: MiniAppConfig, options?: DeviceOptions) {
  const scanner = scan(api);
  let cancel: () => void | Promise<void> = () => {};
  return readable<ALLBlueDevice>(sink => {
    const signal = options?.signal;
    if (signal?.aborted) return sink.close();
    try { requireDiscovery(api, options?.transport === "all" ? "ble" : options?.transport ?? "ble"); }
    catch (error) { sink.error(error); return; }
    const sub: Subscriber = {
      found(rows) {
        try {
          for (const row of rows) {
            const d = device(row);
            if (!d || (!d.name && config.allowUnnamedDevices === false) || (options?.filter && !options.filter(d))) continue;
            sink.enqueue(d);
          }
        } catch (error) { sub.end(error); }
      },
      end(error) {
        void Promise.resolve(cancel()).catch(() => {});
        if (error !== undefined) sink.error(error);
        else sink.close();
      },
    };
    const preparing = new AbortController();
    const abort = () => sub.end();
    cancel = () => {
      preparing.abort();
      signal?.removeEventListener("abort", abort);
      return scanner.remove(sub);
    };
    signal?.addEventListener("abort", abort);
    void requireMiniAppAccess(api, AccessRequest.discover("ble"), options?.interactive, preparing.signal).then(
      () => { if (!preparing.signal.aborted) void scanner.add(sub); },
      error => { if (!preparing.signal.aborted) sub.end(error); },
    );
  }, () => cancel());
}
