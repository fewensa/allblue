import { unsupportedAccessories } from "@allbluex/core";
import { grantedDevices, prepareWebAccess, requireReady } from "./access.js";
import { AccessRequest, openWithRetry, type OpenOptions, throwIfAborted } from "@allbluex/core";
import {
  UnsupportedError,
  type ALLBlueDevice,
  type AccessResult,
  type BleChannel,
  type BleEndpoint,
  type DeviceOptions,
  type Endpoint,
  type SignalOptions,
} from "@allbluex/core";
import { openSelected, retryable } from "./open-attempt.js";
import type { WebALLBlueChannel } from "./web_channel.js";
import { webBleState } from "./ble-state.js";
import { advertisedDevice, openWebBle } from "./ble_web.js";
import { openWebSerial, serialPortToALLBlueDevice } from "./serial_web.js";
import { openWebUsb, usbDeviceToALLBlueDevice } from "./usb_web.js";
import {
  getWebNavigator,
  mapWebError,
  type WebSerialPort,
  type WebUsbDevice,
  type WebBluetoothDevice,
  type WebUsbConnectionEvent,
} from "./web_types.js";

async function collectDevices(options?: DeviceOptions): Promise<ALLBlueDevice[]> {
  try {
    return await grantedDevices(options) ?? [];
  } catch (error) {
    throw mapWebError(error, "Browser device enumeration failed");
  }
}

function discoverDevices({ transport = "all", filter, signal }: DeviceOptions = {}): ReadableStream<ALLBlueDevice> {
  const advertisements = new AbortController();
  const removeListeners: (() => void)[] = [];
  let closed = false;
  let onUsbConnect: ((event: WebUsbConnectionEvent) => void) | undefined;
  let onSerialConnect: ((event: Event) => void) | undefined;
  let onAbort: (() => void) | undefined;

  const cleanup = () => {
    if (closed) {
      return;
    }
    closed = true;
    advertisements.abort();
    for (const remove of removeListeners) remove();
    const nav = getWebNavigator();
    if (onUsbConnect && nav.usb?.removeEventListener) {
      nav.usb.removeEventListener("connect", onUsbConnect);
    }
    if (onSerialConnect && nav.serial?.removeEventListener) {
      nav.serial.removeEventListener("connect", onSerialConnect);
    }
    if (onAbort) {
      signal?.removeEventListener("abort", onAbort);
    }
  };

  return new ReadableStream<ALLBlueDevice>({
    start: controller => {
      if (signal?.aborted) {
        cleanup();
        controller.close();
        return;
      }
      const emit = (device: ALLBlueDevice) => {
        if (closed) {
          return;
        }
        if (filter && !filter(device)) {
          return;
        }
        try {
          controller.enqueue(device);
        } catch {
          cleanup();
        }
      };

      onAbort = () => {
        cleanup();
        try {
          controller.close();
        } catch {
          // Stream already closed.
        }
      };
      signal?.addEventListener("abort", onAbort, { once: true });

      const nav = getWebNavigator();
      if ((transport === "all" || transport === "usb") && nav.usb?.addEventListener) {
        onUsbConnect = event => emit(usbDeviceToALLBlueDevice(event.device));
        nav.usb.addEventListener("connect", onUsbConnect);
      }
      if ((transport === "all" || transport === "serial") && nav.serial?.addEventListener) {
        onSerialConnect = event => {
          const port = event.target as WebSerialPort | null;
          if (port && typeof port.getInfo === "function") {
            emit(serialPortToALLBlueDevice(port));
          }
        };
        nav.serial.addEventListener("connect", onSerialConnect);
      }

      const query: DeviceOptions = { transport };
      if (signal !== undefined) query.signal = signal;
      void grantedDevices(query).then(
        initial => {
          if (closed) return;
          if (!initial) {
            cleanup();
            controller.error(new UnsupportedError("Browser discovery is unavailable for " + transport));
            return;
          }
          for (const device of initial) {
            emit(device);
            const endpoint = device.toEndpoint();
            if (endpoint.transport !== "ble") continue;
            const source = endpoint.device as WebBluetoothDevice;
            if (!source.watchAdvertisements) continue;
            const update = (event: Event) => emit(advertisedDevice(source, event));
            source.addEventListener("advertisementreceived", update);
            removeListeners.push(() => source.removeEventListener("advertisementreceived", update));
            // Some browsers expose this experimental method but deny observations.
            void source.watchAdvertisements({ signal: advertisements.signal }).catch(() => {});
          }
        },
        error => {
          if (!closed) {
            cleanup();
            try {
              controller.error(mapWebError(error, "Browser discovery failed"));
            } catch {
              // Stream already closed.
            }
          }
        },
      );
    },
    cancel: () => {
      cleanup();
    },
  });
}

function openEndpoint(target: BleEndpoint, options?: OpenOptions): Promise<WebALLBlueChannel & BleChannel>;
function openEndpoint(target: Endpoint, options?: OpenOptions): Promise<WebALLBlueChannel>;
function openEndpoint(target: Endpoint, options: OpenOptions = {}): Promise<WebALLBlueChannel> {
  return openWithRetry(options, async signal =>
    requireReady(await prepareWebAccess(AccessRequest.open(target),
      options.interactive ? "interactiveOpen" : "passiveOpen", signal ? { signal } : {})),
    (endpoint, signal) => {
      const ms = endpoint.transport === "ble" ? endpoint.connectTimeoutMs :
        endpoint.transport === "usb" ? endpoint.openTimeoutMs : undefined;
      const run = (scope?: AbortSignal) => openSelected(endpoint, scope, () => openPrepared(endpoint, scope));
      if (ms === undefined) return run(signal);
      return openWithRetry({ ...(signal && { signal }), retry: { maxAttempts: 1, delayMs: 0, timeoutMs: ms } },
        async () => endpoint, (_, scope) => run(scope), () => false);
    }, retryable);
}

async function openPrepared(endpoint: Endpoint, signal?: AbortSignal): Promise<WebALLBlueChannel> {
  throwIfAborted(signal);
  switch (endpoint.transport) {
    case "ble":
      return openWebBle(endpoint, endpoint.device as WebBluetoothDevice, signal);
    case "usb":
      return openWebUsb(endpoint, endpoint.device as WebUsbDevice, signal);
    case "serial":
      return openWebSerial(endpoint, endpoint.port as WebSerialPort, signal);
    case "net": throw new UnsupportedError("Raw network sockets are unavailable in browsers");
    case "classic":
      throw new UnsupportedError(
        "Bluetooth Classic RFCOMM is not supported in browser Web APIs",
      );
  }
}

function requestAccess(request: Exclude<AccessRequest, { operation: "discover" }>, options?: SignalOptions): Promise<AccessResult<Endpoint>>;
function requestAccess(request: AccessRequest, options?: SignalOptions): Promise<AccessResult>;
function requestAccess(request: AccessRequest, options?: SignalOptions) {
  return prepareWebAccess(request, "request", options);
}

export const ALLBlue = {
  classic: unsupportedAccessories("Web Bluetooth"),
  ble: webBleState,
  open: openEndpoint,
  devices: collectDevices,
  discover: discoverDevices,
  requestAccess,
  accessStatus: (request: AccessRequest, options?: SignalOptions) => prepareWebAccess(request, "status", options),
};
