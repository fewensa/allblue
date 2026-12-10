import {
  deviceText,
  type AccessRequest, CancelledError, InvalidArgumentError, NotFoundError, PermissionError,
  TimeoutError, UnsupportedError, throwIfAborted,
  type AccessResult, type ALLBlueDevice, type DeviceOptions, type Endpoint, type SignalOptions, type UsbEndpoint,
} from "@allbluex/core";
import { bleChooserOptions, listWebBleDevices } from "./ble_web.js";
import { serialPortId, listWebSerialDevices } from "./serial_web.js";
import { usbDeviceId, listWebUsbDevices } from "./usb_web.js";
import {
  getWebNavigator, mapWebError, raceAbort,
  type WebBluetoothDevice, type WebSerialPort, type WebUsbDevice,
} from "./web_types.js";

import { supportsTransport, unsupportedTransport } from "./capabilities.js";

type Intent = "status" | "request" | "interactiveOpen" | "passiveOpen";

/** Passive snapshot shared by accessStatus, requestAccess, devices and discovery. */
export async function grantedDevices({ transport = "all", signal, filter }: DeviceOptions = {}): Promise<ALLBlueDevice[] | undefined> {
  throwIfAborted(signal);
  const nav = getWebNavigator();
  const probes = [];
  if ((transport === "all" || transport === "ble") && nav.bluetooth?.getDevices) probes.push(listWebBleDevices());
  if ((transport === "all" || transport === "usb") && nav.usb?.getDevices) probes.push(listWebUsbDevices());
  if ((transport === "all" || transport === "serial") && nav.serial?.getPorts) probes.push(listWebSerialDevices());
  if (!probes.length) return undefined;
  const rows = (await raceAbort(signal, Promise.all(probes))).flat();
  return filter ? rows.filter(filter) : rows;
}

// 'select' is deliberately dispatched before the first await in a click handler.
async function resolveTarget(ep: Endpoint, select: boolean, intent: Intent, signal?: AbortSignal): Promise<AccessResult<Endpoint>> {
  const nav = getWebNavigator();
  const choosing = select && intent !== "status";
  switch (ep.transport) {
    case "ble": {
      const api = nav.bluetooth;
      if (!api) return { status: "unsupported" };
      if (intent === "status" && !select && !api.getDevices) return { status: "unknown" };
      let device = ep.device as WebBluetoothDevice | undefined;
      if (device && (typeof device.gatt?.connect !== "function" || (ep.deviceId && ep.deviceId !== device.id))) {
        throw new InvalidArgumentError("Bluetooth handle does not match endpoint");
      }
      if (select && !api.requestDevice) return { status: "unsupported" };
      if (choosing) {
        device = await raceAbort(signal, api.requestDevice(bleChooserOptions(ep)));
      } else if (select) return { status: "selectionNeeded" };
      else if (!device || (intent === "status" && api.getDevices)) {
        if (!api.getDevices) return { status: ep.deviceId ? "unknown" : "selectionNeeded" };
        const granted = await raceAbort(signal, api.getDevices());
        device = granted.find(d => ep.device ? d === ep.device : d.id === ep.deviceId);
      }
      if (!device) return { status: ep.deviceId ? "unavailable" : "selectionNeeded" };
      if (ep.deviceId && device.id !== ep.deviceId) return { status: "unavailable" };
      return { status: "ready", endpoint: { ...ep, device, deviceId: device.id } };
    }
    case "usb": {
      const api = nav.usb;
      if (!api) return { status: "unsupported" };
      if (intent === "status" && !select && !api.getDevices) return { status: "unknown" };
      let device = ep.device as WebUsbDevice | undefined;
      if (device && (typeof device.open !== "function" || !matchesUsb(device, ep))) {
        throw new InvalidArgumentError("USB handle does not match endpoint");
      }
      if (select && !api.requestDevice) return { status: "unsupported" };
      if (choosing) {
        const filter = {
          ...(ep.vid !== undefined && { vendorId: ep.vid }),
          ...(ep.pid !== undefined && { productId: ep.pid }),
          ...(ep.serialNumber !== undefined && { serialNumber: ep.serialNumber }),
        };
        device = await raceAbort(signal, api.requestDevice({ filters: ep.filters ?? (Object.keys(filter).length ? [filter] : []) }));
      } else if (select) return { status: "selectionNeeded" };
      else if (!device || (intent === "status" && api.getDevices)) {
        if (!api.getDevices) return { status: "unknown" };
        const granted = await raceAbort(signal, api.getDevices());
        const matches = granted.filter(d => (!ep.device || ep.device === d) && matchesUsb(d, ep));
        if (matches.length > 1 || (!ep.device && !ep.deviceId && ep.vid === undefined && !ep.serialNumber)) {
          return { status: "selectionNeeded" };
        }
        device = matches[0];
      }
      if (!device || !matchesUsb(device, ep)) return { status: ep.deviceId || ep.serialNumber || ep.device ? "unavailable" : "selectionNeeded" };
      return { status: "ready", endpoint: { ...ep, device, ...(device.vendorId !== undefined && device.productId !== undefined && { deviceId: usbDeviceId(device) }) } };
    }
    case "serial": {
      const api = nav.serial;
      if (!api) return { status: "unsupported" };
      if (intent === "status" && !select && !api.getPorts) return { status: "unknown" };
      let port = ep.port as WebSerialPort | undefined;
      if (port && (typeof port.open !== "function" || (ep.path && ep.path !== serialPortId(port)))) {
        throw new InvalidArgumentError("Serial handle does not match endpoint");
      }
      if (select && !api.requestPort) return { status: "unsupported" };
      if (choosing) {
        const filter = {
          ...(ep.vid !== undefined && { usbVendorId: ep.vid }),
          ...(ep.pid !== undefined && { usbProductId: ep.pid }),
        };
        port = await raceAbort(signal, api.requestPort(Object.keys(filter).length ? { filters: [filter] } : undefined));
      } else if (select) return { status: "selectionNeeded" };
      else if (!port || (intent === "status" && api.getPorts)) {
        if (!api.getPorts) return { status: "unknown" };
        const ports = await raceAbort(signal, api.getPorts());
        const matches = ports.filter(p => {
          const info = p.getInfo();
          return (!ep.port || ep.port === p) && (!ep.path || ep.path === serialPortId(p))
            && (ep.vid === undefined || ep.vid === info.usbVendorId)
            && (ep.pid === undefined || ep.pid === info.usbProductId);
        });
        if (matches.length > 1 || (!ep.path && !ep.port && ep.vid === undefined)) return { status: "selectionNeeded" };
        port = matches[0];
      }
      if (!port || (ep.path && ep.path !== serialPortId(port))) return { status: ep.path || ep.port ? "unavailable" : "selectionNeeded" };
      return { status: "ready", endpoint: { ...ep, port, path: serialPortId(port) } };
    }
    default: return { status: "unsupported" };
  }
}

function matchesUsb(device: WebUsbDevice, ep: UsbEndpoint): boolean {
  return (ep.vid === undefined || ep.vid === device.vendorId)
    && (ep.pid === undefined || ep.pid === device.productId)
    && (!ep.deviceId || ep.deviceId === usbDeviceId(device))
    && (!ep.serialNumber || ep.serialNumber === device.serialNumber
      || ((!!ep.deviceId || ep.device === device) && ep.serialNumber === deviceText(device.serialNumber)));
}

function template(ep: Endpoint): boolean {
  switch (ep.transport) {
    case "ble": return !ep.device && !ep.deviceId;
    case "usb": return !ep.device && !ep.deviceId && !ep.serialNumber;
    case "serial": return !ep.port && !ep.path;
    default: return false;
  }
}

export function prepareWebAccess(request: Extract<AccessRequest, { endpoint: Endpoint }>,
  intent: Intent, options?: SignalOptions): Promise<AccessResult<Endpoint>>;
export function prepareWebAccess(request: AccessRequest, intent: Intent, options?: SignalOptions): Promise<AccessResult>;
export async function prepareWebAccess(request: AccessRequest, intent: Intent, options: SignalOptions = {}): Promise<AccessResult> {
  const { signal } = options;
  try {
    throwIfAborted(signal);
    if (request.operation === "localNetwork") return { status: "unsupported" };
    if (globalThis.isSecureContext === false) {
      return { status: "missingConfiguration", message: "Browser hardware access requires a secure context" };
    }
    if (request.operation === "pair") return { status: "unsupported" };
    if (request.operation === "discover") {
      const { transport } = request;
      if (!supportsTransport(transport)) return { status: "unsupported", message: unsupportedTransport(transport) };
      await grantedDevices({ transport, ...options });
      return { status: "ready", endpoint: undefined };
    }
    const select = request.operation === "select" || (intent === "interactiveOpen" && template(request.endpoint));
    const result = await resolveTarget(request.endpoint, select, intent, signal);
    return result.status === "unsupported" && !result.message
      ? { ...result, message: unsupportedTransport(request.endpoint.transport) }
      : result;
  } catch (error) {
    const mapped = mapWebError(error, "Browser access failed");
    if (mapped instanceof TimeoutError) return { status: "timeout", message: mapped.message };
    if (mapped instanceof CancelledError || (mapped instanceof NotFoundError &&
        (request.operation === "select" || intent === "interactiveOpen"))) return { status: "cancelled", message: mapped.message };
    if (mapped instanceof NotFoundError) return { status: "unavailable", message: mapped.message };
    if (mapped instanceof PermissionError) return { status: "denied", message: mapped.message };
    if (mapped instanceof UnsupportedError) return { status: "unsupported", message: mapped.message };
    throw mapped;
  }
}

export function requireReady<E>(result: AccessResult<E>): E {
  if (result.status === "ready") return result.endpoint;
  const message = result.message ?? `Browser access: ${result.status}`;
  switch (result.status) {
    case "unsupported": throw new UnsupportedError(message);
    case "unavailable": throw new NotFoundError(message);
    case "cancelled": throw new CancelledError(message);
    case "timeout": throw new TimeoutError(message);
    default: throw new PermissionError(message);
  }
}
