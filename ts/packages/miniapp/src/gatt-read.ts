import { BusyError, DisconnectedError, InvalidArgumentError, NotFoundError, UnsupportedError } from "@allbluex/core";
import { call, type Address, type MiniAppBleApi, type ValueEvent } from "./host.js";
import { notifies, uuid, type Handles } from "./profile.js";
import { bounded } from "./wait.js";

function key(address: Address) { return uuid(address.serviceId) + "/" + uuid(address.characteristicId); }

export async function readTarget(api: MiniAppBleApi, deviceId: string, handles: Handles,
  characteristic: string, service: string | undefined, guard: <T>(op: () => Promise<T>) => Promise<T>) {
  const { services } = await guard(() => call(api, "getBLEDeviceServices", { deviceId }));
  const matches = [];
  for (const { uuid: serviceId } of services) {
    if (service !== undefined && uuid(serviceId) !== uuid(service)) continue;
    const { characteristics } = await guard(() => call(api, "getBLEDeviceCharacteristics", { deviceId, serviceId }));
    for (const c of characteristics) {
      if (uuid(c.uuid) === uuid(characteristic)) matches.push({ c, serviceId });
    }
  }
  if (!matches.length) throw new NotFoundError("GATT characteristic not found");
  if (matches.length > 1) throw new InvalidArgumentError("Ambiguous GATT characteristic");
  const { c, serviceId } = matches[0];
  const subscribed = [handles.flow, handles.input && notifies(handles.input) ? handles.input : undefined];
  if (!c.properties.read || (uuid(serviceId) === uuid(handles.serviceId) &&
      subscribed.some(s => s && uuid(s.uuid) === uuid(c.uuid)))) {
    throw new UnsupportedError("GATT read requires a readable characteristic with no active subscription");
  }
  return { deviceId, serviceId, characteristicId: c.uuid };
}

type Pending = { resolve(bytes: Uint8Array): void; reject(error: Error): void };
export class GattReads {
  private pending = new Map<string, Pending>();
  constructor(private api: MiniAppBleApi) {}
  async request(address: Address, deadline: number, signal?: AbortSignal) {
    if (!this.api.onBLECharacteristicValueChange) throw new UnsupportedError("BLE value events unavailable");
    const id = key(address);
    if (this.pending.has(id)) throw new BusyError("Previous GATT response is still outstanding");
    return bounded(() => new Promise<Uint8Array>((resolve, reject) => {
      const pending = { resolve, reject };
      this.pending.set(id, pending);
      // A timeout cannot cancel an ATT request. Keep its slot until the host
      // delivers or rejects it so a late reply cannot satisfy a later read.
      void call(this.api, "readBLECharacteristicValue", address).catch(error => {
        if (this.pending.get(id) === pending) this.pending.delete(id);
        reject(error);
      });
    }), signal, deadline);
  }
  value(event: ValueEvent) {
    const id = key(event);
    const pending = this.pending.get(id);
    if (!pending) return false;
    this.pending.delete(id);
    pending.resolve(new Uint8Array(event.value).slice());
    return true;
  }
  close() {
    for (const op of this.pending.values()) op.reject(new DisconnectedError("BLE connection closed"));
    this.pending.clear();
  }
}
