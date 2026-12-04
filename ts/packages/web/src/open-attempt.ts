import { BusyError, throwIfAborted, type Endpoint } from "@allbluex/core";
import { mapWebError } from "./web_types.js";

const transient = new WeakSet<Error>();

// Restrict classification to the native acquisition call on a selected target.
// NetworkError includes physical disconnect, and InvalidStateError can mean an
// already-open port. Neither alone identifies a safe repeatable failure.
export function connectError(error: unknown, fallback: string) {
  const result = mapWebError(error, fallback);
  if (error instanceof Error && (error.name === "TimeoutError" || error.name === "BusyError")) transient.add(result);
  return result;
}
export function retryable(error: unknown) {
  return error instanceof Error && transient.has(error);
}

const opening = new WeakSet<object>();
export async function openSelected<T extends { close(): Promise<void> }>(
  endpoint: Endpoint, signal: AbortSignal | undefined, open: () => Promise<T>,
): Promise<T> {
  const object = endpoint.transport === "serial" ? endpoint.port :
    endpoint.transport === "usb" || endpoint.transport === "ble" ? endpoint.device : undefined;
  if (!object || typeof object !== "object") return open();
  if (opening.has(object)) throw new BusyError("A browser open is still settling for this device");
  opening.add(object);
  try {
    const channel = await open();
    if (signal?.aborted) { await channel.close(); throwIfAborted(signal); }
    return channel;
  } finally { opening.delete(object); }
}
