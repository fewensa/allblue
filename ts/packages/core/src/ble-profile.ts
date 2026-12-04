import { InvalidArgumentError, NotFoundError } from "./errors.js";
import type { WriteMode } from "./flow.js";

export interface BleUuidMatch { kind: "exact" | "prefix" | "pattern"; value: string }
export const BleUuidMatch = {
  exact: (value: string): BleUuidMatch => ({ kind: "exact", value }),
  prefix: (value: string): BleUuidMatch => ({ kind: "prefix", value }),
  pattern: (value: string): BleUuidMatch => ({ kind: "pattern", value }),
};
export interface BleProfileCandidate {
  service: BleUuidMatch;
  write: BleUuidMatch;
  notify?: BleUuidMatch;
  flow?: BleUuidMatch;
}
export interface BleProfileInfo {
  readonly serviceUuid: string;
  readonly writeUuid: string;
  readonly notifyUuid?: string;
  readonly flowUuid?: string;
  readonly writeWithResponse: boolean;
  readonly writeMode: WriteMode;
}
export function canonicalBleUuid(value: string) {
  const lower = value.toLowerCase().replace(/^0x/, "");
  return /^(?:[0-9a-f]{4}|[0-9a-f]{8})$/.test(lower)
    ? lower.padStart(8, "0") + "-0000-1000-8000-00805f9b34fb" : lower;
}
function matcher(selector: BleUuidMatch) {
  const pattern = selector.value.toLowerCase();
  if (selector.kind === "exact") {
    const id = canonicalBleUuid(pattern);
    if (!/^[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}$/.test(id)) throw new InvalidArgumentError("Invalid exact UUID");
    return (value: string) => canonicalBleUuid(value) === id;
  }
  const valid = selector.kind === "prefix" ? /^[\da-f-]+$/.test(pattern)
    : selector.kind === "pattern" && /^[\da-f?*-]+$/.test(pattern);
  if (!valid || pattern.length > 72) {
    throw new InvalidArgumentError("Invalid BLE UUID selector");
  }
  if (selector.kind === "prefix") return (value: string) => canonicalBleUuid(value).startsWith(pattern);
  return (value: string) => {
    const text = canonicalBleUuid(value);
    const row = new Array<boolean>(text.length + 1).fill(false);
    row[0] = true;
    for (const token of pattern) {
      let previous = row[0];
      row[0] &&= token === "*";
      for (let i = 0; i < text.length; i++) {
        const old = row[i + 1];
        row[i + 1] = token === "*" ? old || row[i] : previous && (token === "?" || token === text[i]);
        previous = old;
      }
    }
    return row[text.length];
  };
}
interface Characteristic {
  uuid: string;
  properties?: { notify?: boolean; indicate?: boolean; write?: boolean; writeWithoutResponse?: boolean; writeNoResponse?: boolean };
}
type Selection<T> = { serviceId: string; write: T; input: T | undefined; flow: T | undefined; withResponse: boolean };

export async function selectBleCandidate<T extends Characteristic>(
  candidates: readonly BleProfileCandidate[], services: readonly { uuid: string; characteristics(): Promise<T[]> }[],
  withResponse?: boolean,
): Promise<Selection<T>> {
  const cache = new Map<(typeof services)[number], T[]>();
  for (const candidate of candidates) {
    const serviceMatch = matcher(candidate.service), writeMatch = matcher(candidate.write);
    const notifyMatch = candidate.notify && matcher(candidate.notify), flowMatch = candidate.flow && matcher(candidate.flow);
    let result: Selection<T> | undefined;
    for (const service of services.filter(s => serviceMatch(s.uuid))) {
      const chars = cache.get(service) ?? await service.characteristics();
      cache.set(service, chars);
      const notifications = chars.filter(c => c.properties?.notify || c.properties?.indicate);
      const inputs = notifyMatch ? notifications.filter(c => notifyMatch(c.uuid)) : [undefined];
      const flows = flowMatch ? notifications.filter(c => flowMatch(c.uuid)) : [undefined];
      for (const write of chars.filter(c => writeMatch(c.uuid))) {
        const p = write.properties, noResponse = p?.writeWithoutResponse || p?.writeNoResponse;
        const response = withResponse ?? !noResponse;
        if (!(response ? p?.write : noResponse)) continue;
        for (const input of inputs) for (const flow of flows) {
          if (flow && input && canonicalBleUuid(flow.uuid) === canonicalBleUuid(input.uuid)) continue;
          if (result) throw new InvalidArgumentError("Ambiguous BLE profile candidate");
          result = { serviceId: service.uuid, write, input, flow, withResponse: response };
        }
      }
    }
    if (result) return result;
  }
  throw new NotFoundError("No matching BLE profile candidate");
}
