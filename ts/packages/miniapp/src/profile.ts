import { canonicalBleUuid, selectBleCandidate, InvalidArgumentError, NotFoundError, type BleEndpoint } from "@allbluex/core";
import { call, type MiniAppBleApi, type Characteristic } from "./host.js";

export const uuid = canonicalBleUuid;
export const notifies = (c: Characteristic) => c.properties.notify || c.properties.indicate;
export const noResponse = (c: Characteristic) => c.properties.writeWithoutResponse || c.properties.writeNoResponse;
const writable = (c: Characteristic) => c.properties.write || noResponse(c);

export interface Handles {
  serviceId: string;
  write: Characteristic;
  input: Characteristic | undefined;
  flow: Characteristic | undefined;
  ivt: boolean;
  withResponse?: boolean;
}
type Profile = "ivt-ff00" | "fsc-uart" | "custom";
function select(serviceId: string, chars: Characteristic[], mode: Profile, ep: BleEndpoint): Handles | undefined {
  const find = (id: string) => chars.find(c => uuid(c.uuid) === uuid(id));
  let write: Characteristic | undefined;
  let input: Characteristic | undefined;
  let flow = ep.flowUuid ? find(ep.flowUuid) : undefined;
  if (mode === "ivt-ff00") {
    write = find(ep.writeUuid ?? "ff02");
    input = find(ep.notifyUuid ?? "ff01");
    flow = find(ep.flowUuid ?? "ff03");
  } else if (mode === "fsc-uart") {
    const preferred = ["fff1", "fff2", "fff3", "fff4"].map(find).filter((c): c is Characteristic => !!c);
    write = ep.writeUuid ? find(ep.writeUuid) : preferred.find(writable);
    input = ep.notifyUuid ? find(ep.notifyUuid) : preferred.find(notifies);
  } else {
    write = ep.writeUuid ? find(ep.writeUuid) : chars.find(writable);
    input = ep.notifyUuid ? find(ep.notifyUuid) : chars.find(c => c !== flow && notifies(c));
  }
  if (!write || !writable(write)) return;
  if (ep.notifyUuid && !input || ep.flowUuid && !flow) return;
  input ??= chars.find(c => c !== flow && c.properties.read);
  return { serviceId, write, input, flow, ivt: mode === "ivt-ff00" };
}
export async function resolveProfile(api: MiniAppBleApi, deviceId: string, ep: BleEndpoint,
  guard: <T>(op: () => Promise<T>) => Promise<T>): Promise<Handles> {
  const profile = ep.profile ?? "auto";
  if (profile === "custom" && !ep.serviceUuid) throw new InvalidArgumentError("Missing custom serviceUuid");
  const { services } = await guard(() => call(api, "getBLEDeviceServices", { deviceId }));
  if (profile === "auto" && !ep.serviceUuid && ep.profileCandidates?.length) {
    const result = await selectBleCandidate(ep.profileCandidates, services.map(s => ({
      uuid: s.uuid, characteristics: async () => (await guard(() => call(api, "getBLEDeviceCharacteristics",
        { deviceId, serviceId: s.uuid }))).characteristics,
    })), ep.writeWithResponse);
    return { ...result, ivt: uuid(result.serviceId) === uuid("ff00") && !!result.flow && uuid(result.flow.uuid) === uuid("ff03") };
  }
  const candidates = services.filter(s => !ep.serviceUuid || uuid(ep.serviceUuid) === uuid(s.uuid));
  const cache = new Map<string, Characteristic[]>();
  const modes: Profile[] = profile === "auto" ? ["ivt-ff00", "fsc-uart", "custom"] : [profile];
  for (const mode of modes) {
    for (const { uuid: serviceId } of candidates) {
      if (mode !== "custom" && uuid(serviceId) !== uuid(mode === "ivt-ff00" ? "ff00" : "fff0")
        && (profile === "auto" || !ep.serviceUuid)) continue;
      let chars = cache.get(serviceId);
      if (!chars) {
        chars = (await guard(() => call(api, "getBLEDeviceCharacteristics", { deviceId, serviceId }))).characteristics;
        cache.set(serviceId, chars);
      }
      const handles = select(serviceId, chars, mode, ep);
      if (handles) return handles;
    }
  }
  throw new NotFoundError("No matching writable BLE characteristic");
}
