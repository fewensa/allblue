import { supportedTransports, supportsTransport, unsupportedTransport } from "./capabilities.js";
import { unsupportedAccessories } from "@allbluex/core";
import { grantedDevices, prepareWebAccess, requireReady } from "./access.js";
import { AccessRequest, openWithRetry, openCustomEndpoint, type OpenOptions, throwIfAborted } from "@allbluex/core";
import {
  UnsupportedError,
  type ALLBlueChannel,
  type ALLBlueDevice,
  type AccessResult,
  type BleChannel,
  type BleEndpoint,
  type CustomEndpoint,
  type DeviceOptions,
  type Endpoint,
  type SignalOptions,
} from "@allbluex/core";
import { openSelected, retryable } from "./open-attempt.js";
import type { WebALLBlueChannel } from "./web_channel.js";
import { webBleState } from "./ble-state.js";
import { openWebBle } from "./ble_web.js";
import { openWebSerial } from "./serial_web.js";
import { openWebUsb } from "./usb_web.js";
import { mapWebError, type WebBluetoothDevice, type WebUsbDevice, type WebSerialPort } from "./web_types.js";
import { discoverDevices, isDiscovering, watchDiscoveryState } from "./discovery.js";

async function collectDevices(options?: DeviceOptions): Promise<ALLBlueDevice[]> {
  try {
    const transport = options?.transport ?? "all";
    if (!supportsTransport(transport)) throw new UnsupportedError(unsupportedTransport(transport));
    return await grantedDevices(options) ?? [];
  } catch (error) {
    throw mapWebError(error, "Browser device enumeration failed");
  }
}

function openEndpoint(target: BleEndpoint, options?: OpenOptions): Promise<WebALLBlueChannel & BleChannel>;
function openEndpoint(target: Endpoint, options?: OpenOptions): Promise<WebALLBlueChannel>;
function openEndpoint(target: CustomEndpoint, options?: OpenOptions): Promise<ALLBlueChannel>;
function openEndpoint(target: Endpoint | CustomEndpoint, options: OpenOptions = {}): Promise<ALLBlueChannel> {
  if (target.transport === "custom") return openCustomEndpoint(target, options);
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

function requestAccess(request: Extract<AccessRequest, { endpoint: Endpoint }>, options?: SignalOptions): Promise<AccessResult<Endpoint>>;
function requestAccess(request: AccessRequest, options?: SignalOptions): Promise<AccessResult>;
function requestAccess(request: AccessRequest, options?: SignalOptions) {
  return prepareWebAccess(request, "request", options);
}

export const ALLBlue = {
  supportedTransports,
  supportsTransport,
  classic: unsupportedAccessories("Web Bluetooth"),
  net: {
    async interfaces(): Promise<import("@allbluex/core").NetInterface[]> {
      throw new UnsupportedError("The browser cannot list OS network interfaces and prefixes");
    },
  },
  ble: webBleState,
  open: openEndpoint,
  devices: collectDevices,
  discover: discoverDevices,
  isDiscovering,
  watchDiscoveryState,
  requestAccess,
  accessStatus: (request: AccessRequest, options?: SignalOptions) => prepareWebAccess(request, "status", options),
};
