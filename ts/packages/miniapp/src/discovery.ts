import { UnsupportedError, type ALLBlueDevice, type DeviceDetail, type DeviceOptions } from "@allbluex/core";
import { adapter, call, type MiniAppBleApi, type MiniAppConfig, type RawDevice } from "./host.js";
import { readable } from "./streams.js";
import { bounded } from "./wait.js";

export interface MiniAppDevice extends ALLBlueDevice {
  readonly detail: Extract<DeviceDetail, { kind: "ble" }> & { readonly advertisedServices: readonly string[] };
  readonly deviceId: string;
  readonly macAddress?: string;
}
function device(raw: RawDevice): MiniAppDevice {
  const ad = new Uint8Array(raw.advertisData ?? new ArrayBuffer(0));
  const hex = ad.length >= 8 ? Array.from(ad.subarray(2, 8), b => b.toString(16).padStart(2, "0")).join("")
    : /^(?:[\da-f]{12}|(?:[\da-f]{2}:){5}[\da-f]{2})$/i.test(raw.deviceId) ? raw.deviceId.replace(/:/g, "") : "";
  const macAddress = hex.toUpperCase().match(/../g)?.join(":");
  const advertisedServices = [...(raw.advertisServiceUUIDs ?? [])];
  const address = raw.address ?? (/^(?:[\da-f]{2}:){5}[\da-f]{2}$/i.test(raw.deviceId) ? raw.deviceId : undefined);
  const legacyRecord = ad.length < 2 ? [] : [{ companyId: ad[0] | ad[1] << 8, data: ad.slice(2) }];
  const manufacturerData = raw.manufacturerData?.map(({ companyId, data }) =>
    ({ companyId, data: new Uint8Array(data).slice() })) ?? legacyRecord;
  const detail = {
    kind: "ble" as const, rssi: raw.RSSI ?? 0, connectable: raw.connectable ?? true,
    serviceUuids: advertisedServices, advertisedServices,
    manufacturerData,
    ...(raw.localName !== undefined && { localName: raw.localName }),
    ...(address !== undefined && { address }),
    ...(raw.txPowerLevel !== undefined && { txPowerDbm: raw.txPowerLevel }),
    ...(raw.serviceData && { serviceData: Object.fromEntries(Object.entries(raw.serviceData)
      .map(([id, data]) => [id, new Uint8Array(data).slice()])) }),
  };
  return {
    id: raw.deviceId, deviceId: raw.deviceId, ...(macAddress && { macAddress }),
    name: raw.name || raw.localName || "", transport: "ble", detail,
    toEndpoint: () => ({ transport: "ble", deviceId: raw.deviceId }),
  };
}
function ble(options?: DeviceOptions) {
  return !options?.transport || options.transport === "ble" || options.transport === "all";
}
export async function devices(api: MiniAppBleApi, options?: DeviceOptions) {
  if (!ble(options)) return [];
  await bounded(() => adapter(api), options?.signal);
  const [connected, known] = await bounded(() => Promise.all([
    api.getConnectedBluetoothDevices && call(api, "getConnectedBluetoothDevices", { services: [] }),
    api.getBluetoothDevices && call(api, "getBluetoothDevices", {}),
  ]), options?.signal);
  const found = new Map<string, MiniAppDevice>();
  for (const row of [...(connected?.devices ?? []), ...(known?.devices ?? [])]) {
    found.set(row.deviceId, device(row));
  }
  return [...found.values()].filter(d => !options?.filter || options.filter(d));
}

type Subscriber = { found(rows: RawDevice[]): void; end(error?: unknown): void };
class Scan {
  readonly subscribers = new Set<Subscriber>();
  private queue = Promise.resolve();
  private active = false;
  private listening = false;
  constructor(private api: MiniAppBleApi) {}
  private receive = (event: { devices: RawDevice[] }) => {
    for (const sub of this.subscribers) sub.found(event.devices);
  };
  private schedule(op: () => Promise<void>) {
    const next = this.queue.then(op);
    this.queue = next.catch(() => {});
    return next;
  }
  add(sub: Subscriber) {
    this.subscribers.add(sub);
    return this.schedule(async () => {
      if (!this.subscribers.has(sub) || this.active) return;
      await adapter(this.api);
      if (!this.subscribers.has(sub)) return;
      if (!this.api.onBluetoothDeviceFound) throw new UnsupportedError("Discovery events unavailable");
      if (!this.listening) {
        this.api.onBluetoothDeviceFound(this.receive);
        this.listening = true;
      }
      this.active = true;
      await call(this.api, "startBluetoothDevicesDiscovery", { allowDuplicatesKey: false, interval: 0, services: [] });
    }).catch(error => {
      for (const subscriber of this.subscribers) subscriber.end(error);
    });
  }
  remove(sub: Subscriber) {
    this.subscribers.delete(sub);
    return this.schedule(async () => { if (!this.subscribers.size) await this.stop(); });
  }
  beforeConnect() {
    const stopping = this.schedule(() => this.stop(true));
    for (const sub of this.subscribers) sub.end();
    return stopping;
  }
  private async stop(force = false) {
    if (this.listening && this.api.offBluetoothDeviceFound) {
      this.api.offBluetoothDeviceFound(this.receive);
      this.listening = false;
    }
    if (!this.active && !force) return;
    this.active = false;
    await call(this.api, "stopBluetoothDevicesDiscovery", {}).catch(() => {});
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
    if (signal?.aborted || !ble(options)) return sink.close();
    const sub: Subscriber = {
      found(rows) {
        try {
          for (const row of rows) {
            const d = device(row);
            if ((!d.name && config.allowUnnamedDevices === false) || (options?.filter && !options.filter(d))) continue;
            sink.enqueue(d);
          }
        } catch (error) { sub.end(error); }
      },
      end(error) {
        void cancel();
        if (error !== undefined) sink.error(error);
        else sink.close();
      },
    };
    const abort = () => sub.end();
    cancel = () => {
      signal?.removeEventListener("abort", abort);
      return scanner.remove(sub);
    };
    signal?.addEventListener("abort", abort);
    void scanner.add(sub);
  }, () => cancel());
}
