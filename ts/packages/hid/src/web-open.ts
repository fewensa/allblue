import { InvalidArgumentError, openWithRetry, throwIfAborted, TimeoutError } from "@allbluex/core";
import { HidBusyError, HidInvalidArgumentError, HidNotFoundError, HidPermissionError, HidTimeoutError, type ALLBlueHidInfo, type HidOpenOptions } from "./hid_types.js";
import { deviceIdFor, getWebHid, lookupRegisteredWebHidDevice, mapWebHidError, type WebHidDeviceLike } from "./web_hid_types.js";

const opening = new WeakSet<WebHidDeviceLike>();
const transient = new WeakSet<Error>();

async function select(target: ALLBlueHidInfo | string, options: HidOpenOptions, signal?: AbortSignal) {
  const host = getWebHid();
  const key = typeof target === "string" ? target : target.id || target.path;
  const known = lookupRegisteredWebHidDevice(key);
  if (known) return known;
  if (key.startsWith("webhid:") || !options.interactive) {
    let candidates: WebHidDeviceLike[];
    try { candidates = await host.getDevices(); }
    catch (error) { throw mapWebHidError(error, "WebHID enumeration failed"); }
    throwIfAborted(signal);
    const selected = candidates.find(d => deviceIdFor(d) === key);
    if (selected) return selected;
    if (key.startsWith("webhid:")) throw new HidNotFoundError("Selected HID collection has disappeared");
    throw new HidPermissionError("WebHID device selection is required");
  }
  // An unknown template needs a user gesture. Start the chooser before yielding.
  const filters = options.filters ?? (typeof target === "string" ? [] : [{
    vendorId: target.vid, productId: target.pid,
    ...(target.usagePage ? { usagePage: target.usagePage } : {}),
    ...(target.usage ? { usage: target.usage } : {}),
  }]);
  try {
    const [device] = await host.requestDevice({ filters });
    if (!device) throw new HidNotFoundError("No HID device selected");
    return device;
  } catch (error) { throw mapWebHidError(error, "WebHID selection failed"); }
}

export async function openWebHid<T extends { close(): Promise<void> }>(target: ALLBlueHidInfo | string,
  options: HidOpenOptions, attach: (device: WebHidDeviceLike) => T): Promise<T> {
  try {
    return await openWithRetry(options, signal => select(target, options, signal), async (device, signal) => {
      if (opening.has(device)) throw new HidBusyError("WebHID acquisition is still pending");
      opening.add(device);
      try {
        if (!device.opened) {
          try { await device.open(); }
          catch (error) {
            let failure = mapWebHidError(error, "Failed to open WebHID device");
            if (error instanceof Error && (error.name === "BusyError" || error.name === "TimeoutError")) {
              if (device.opened) await device.close();
              if (error.name === "BusyError") failure = new HidBusyError(error.message);
              transient.add(failure);
            }
            throw failure;
          }
          if (signal?.aborted) { await device.close(); throwIfAborted(signal); }
        }
        return attach(device);
      } finally { opening.delete(device); }
    }, error => error instanceof Error && transient.has(error));
  } catch (error) {
    if (error instanceof InvalidArgumentError) throw new HidInvalidArgumentError(error.message);
    if (error instanceof TimeoutError) throw new HidTimeoutError(error.message);
    throw error;
  }
}
