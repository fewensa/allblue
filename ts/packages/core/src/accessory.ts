import type { ALLBlueDevice } from "./device.js";
import { UnsupportedError } from "./errors.js";

export interface AccessoryEvent { attached: boolean; device: ALLBlueDevice }
export interface ClassicAccessories {
  showAccessoryPicker(options?: { timeoutMs?: number }): Promise<void>;
  watchAccessories(options?: { signal?: AbortSignal }): ReadableStream<AccessoryEvent>;
}

/** Browser and MiniApp hosts expose no ExternalAccessory picker or notification center. */
export function unsupportedAccessories(host: string): ClassicAccessories {
  const error = () => new UnsupportedError(host + " has no ExternalAccessory API");
  return {
    async showAccessoryPicker() { throw error(); },
    watchAccessories() { return new ReadableStream({ start(c) { c.error(error()); } }); },
  };
}
