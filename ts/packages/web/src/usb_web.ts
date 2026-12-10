import { deviceText } from "@allbluex/core";
import { connectError } from "./open-attempt.js";
import {
  DisconnectedError,
  throwIfAborted,
  IoError,
  NotFoundError,
  UnsupportedError,
  type ALLBlueDevice,
  type UsbEndpoint,
  type WriteMode,
} from "@allbluex/core";
import {
  PartialPacketWriteError,
  WebALLBlueChannel,
  type WebTransportAdapter,
  type WebTransportCallbacks,
} from "./web_channel.js";
import {
  copyBuffer,
  getWebNavigator,
  mapWebError,
  raceAbort,
  toArrayBuffer,
  type WebUsbAlternateInterface,
  type WebUsbConnectionEvent,
  type WebUsbDevice,
  type WebUsbEndpoint,
  type WebUsbInterface,
} from "./web_types.js";

const USB_CLASS_PRINTER = 0x07;
const USB_CLASS_VENDOR = 0xff;
const DEFAULT_USB_MAX_PACKET = 16384;

interface SelectedUsbPipe {
  readonly interfaceNumber: number;
  readonly alternateSetting: number;
  readonly outEndpoint: WebUsbEndpoint;
  readonly inEndpoint: WebUsbEndpoint | undefined;
}

function matchEndpoint(ep: WebUsbEndpoint, requested: number | undefined): boolean {
  if (requested === undefined) {
    return true;
  }
  return ep.endpointNumber === requested || ep.endpointNumber === (requested & 0x7f);
}

function pickAlternate(
  iface: WebUsbInterface,
  endpoint: UsbEndpoint,
): SelectedUsbPipe | undefined {
  const candidates: readonly WebUsbAlternateInterface[] =
    iface.alternates.length > 0 ? iface.alternates : [iface.alternate];
  for (const alt of candidates) {
    if (endpoint.alternateSetting !== undefined && endpoint.alternateSetting !== alt.alternateSetting) continue;
    const outEp = alt.endpoints.find(
      ep => ep.type === "bulk" && ep.direction === "out" && matchEndpoint(ep, endpoint.outEndpoint),
    );
    if (!outEp) {
      continue;
    }
    const inEp = alt.endpoints.find(
      ep => ep.type === "bulk" && ep.direction === "in" && matchEndpoint(ep, endpoint.inEndpoint),
    );
    if (endpoint.inEndpoint !== undefined && !inEp) {
      continue;
    }
    return {
      interfaceNumber: iface.interfaceNumber,
      alternateSetting: alt.alternateSetting,
      outEndpoint: outEp,
      inEndpoint: inEp,
    };
  }
  return undefined;
}

function selectUsbPipe(device: WebUsbDevice, endpoint: UsbEndpoint): SelectedUsbPipe {
  const interfaces = device.configuration?.interfaces ?? [];
  if (endpoint.interfaceNumber !== undefined) {
    const explicit = interfaces.find(i => i.interfaceNumber === endpoint.interfaceNumber);
    if (!explicit) {
      throw new NotFoundError(`USB interface ${endpoint.interfaceNumber} not found`);
    }
    const pipe = pickAlternate(explicit, endpoint);
    if (!pipe) {
      throw new NotFoundError(`No matching bulk endpoints on USB interface ${endpoint.interfaceNumber}`);
    }
    return pipe;
  }

  const ranked = [...interfaces].sort((a, b) => {
    const score = (iface: WebUsbInterface) => {
      const cls = iface.alternate.interfaceClass;
      if (cls === USB_CLASS_PRINTER) return 0;
      if (cls === USB_CLASS_VENDOR) return 1;
      return 2;
    };
    return score(a) - score(b);
  });

  for (const iface of ranked) {
    const pipe = pickAlternate(iface, endpoint);
    if (pipe) {
      return pipe;
    }
  }
  throw new NotFoundError("No USB interface with Bulk OUT endpoint found");
}

class WebUsbAdapter implements WebTransportAdapter {
  readonly initialMaxPacketSize = DEFAULT_USB_MAX_PACKET;
  readonly defaultWriteMode: WriteMode = "chunked";
  readonly writeConfirmation = "osAccepted";

  private closed = false;
  private reading = false;
  private callbacks: WebTransportCallbacks | undefined;
  private stopWatchingDisconnect: (() => void) | undefined;
  private closing: Promise<void> | undefined;

  constructor(
    private readonly device: WebUsbDevice,
    private readonly pipe: SelectedUsbPipe,
    readonly pullMode: boolean,
  ) {}

  async start(callbacks: WebTransportCallbacks): Promise<void> {
    this.callbacks = callbacks;
    const usb = getWebNavigator().usb;
    if (usb?.addEventListener) {
      const onDisconnect = (event: WebUsbConnectionEvent) => {
        if (!this.closed && event.device === this.device) {
          void this.close().catch(() => {});
          callbacks.onDisconnected({ kind: "deviceRemoved" });
        }
      };
      usb.addEventListener("disconnect", onDisconnect);
      this.stopWatchingDisconnect = () => usb.removeEventListener?.("disconnect", onDisconnect);
    }

    if (!this.pullMode) this.requestRead();
  }

  requestRead(length?: number, onEmpty?: () => void): void {
    const endpoint = this.pipe.inEndpoint;
    if (this.reading || this.closed || !endpoint || !this.callbacks) return;
    this.reading = true;
    const size = this.pullMode && length !== undefined ? length : Math.max(endpoint.packetSize || 64, 512);
    void this.readTransfer(endpoint, this.callbacks, size, onEmpty);
  }

  private async readTransfer(endpoint: WebUsbEndpoint, callbacks: WebTransportCallbacks, length: number, onEmpty?: () => void): Promise<void> {
    try {
      const result = await this.device.transferIn(endpoint.endpointNumber, length);
      if (this.closed) return;
      if (result.status !== "ok") {
        if (result.status === "stall") {
          await this.device.clearHalt?.("in", endpoint.endpointNumber).catch(() => {});
        }
        if (!this.closed) callbacks.onReadError(new IoError(`WebUSB transferIn failed with status ${result.status}`));
        return;
      }
      const bytes = result.data ? copyBuffer(result.data) : new Uint8Array();
      if (this.pullMode && !bytes.length) onEmpty?.();
      callbacks.onData(bytes);
    } catch (error) {
      if (!this.closed) {
        const mapped = mapWebError(error, "WebUSB transferIn failed");
        if (mapped instanceof DisconnectedError) callbacks.onDisconnected({ kind: "transportError", message: mapped.message });
        else callbacks.onReadError(mapped);
      }
      return;
    } finally {
      this.reading = false;
    }
    if (!this.pullMode) this.requestRead();
  }

  async sendPacket(slice: Uint8Array, signal?: AbortSignal, beforeSubmit?: AbortSignal): Promise<number> {
    if (this.closed) {
      throw new DisconnectedError("WebUSB device closed");
    }
    throwIfAborted(beforeSubmit);
    try {
      const result = await raceAbort(
        signal,
        this.device.transferOut(this.pipe.outEndpoint.endpointNumber, toArrayBuffer(slice)),
      );
      if (result.status !== "ok") {
        if (result.status === "stall") {
          await this.device.clearHalt?.("out", this.pipe.outEndpoint.endpointNumber).catch(() => {});
        }
        const message = `WebUSB transferOut failed with status ${result.status}`;
        if (result.bytesWritten !== undefined) throw new PartialPacketWriteError(message, result.bytesWritten);
        throw new IoError(message);
      }
      return result.bytesWritten ?? slice.length;
    } catch (error) {
      throw mapWebError(error, "WebUSB transferOut failed");
    }
  }

  close(): Promise<void> {
    return this.closing ??= this.closeDevice();
  }

  private async closeDevice(): Promise<void> {
    this.closed = true;
    this.callbacks = undefined;
    this.stopWatchingDisconnect?.();
    this.stopWatchingDisconnect = undefined;
    await this.device.releaseInterface(this.pipe.interfaceNumber).catch(() => {});
    await this.device.close().catch(() => {});
  }
}

const usbIds = new WeakMap<WebUsbDevice, string>();

export function usbDeviceId(device: WebUsbDevice): string {
  const known = usbIds.get(device);
  if (known) return known;
  const model = [device.vendorId, device.productId].map(n => n.toString(16).padStart(4, "0")).join(":");
  const id = device.serialNumber && !device.serialNumber.includes("\0") ? `usb:${model}:${device.serialNumber}` : `webusb:${model}:${crypto.randomUUID()}`;
  usbIds.set(device, id);
  return id;
}

export function usbDeviceToALLBlueDevice(device: WebUsbDevice): ALLBlueDevice {
  const firstIface = device.configuration?.interfaces?.[0]?.interfaceNumber;
  const serial = deviceText(device.serialNumber);
  const id = usbDeviceId(device);
  const detail: {
    readonly kind: "usb";
    readonly vid: number;
    readonly pid: number;
    readonly serialNumber?: string;
    readonly interfaceNumber?: number;
  } = {
    kind: "usb",
    vid: device.vendorId,
    pid: device.productId,
    ...(serial !== undefined ? { serialNumber: serial } : {}),
    ...(firstIface !== undefined ? { interfaceNumber: firstIface } : {}),
  };
  return {
    id,
    name: deviceText(device.productName) ?? null,
    transport: "usb",
    detail,
    toEndpoint: () => ({
      transport: "usb",
      device,
      deviceId: id,
      vid: device.vendorId,
      pid: device.productId,
      ...(serial !== undefined ? { serialNumber: serial } : {}),
      ...(firstIface !== undefined ? { interfaceNumber: firstIface } : {}),
    }),
  };
}

export async function openWebUsb(
  endpoint: UsbEndpoint,
  device: WebUsbDevice,
  signal?: AbortSignal,
): Promise<WebALLBlueChannel> {
  if (!device.opened) {
    try { await device.open(); }
    catch (error) { throw connectError(error, "Failed to open WebUSB device"); }
  }
  try {
    throwIfAborted(signal);
    if (!device.configuration || (endpoint.configurationValue !== undefined &&
        endpoint.configurationValue !== device.configuration.configurationValue)) {
      const configValue = endpoint.configurationValue ?? device.configurations?.[0]?.configurationValue ?? 1;
      await device.selectConfiguration(configValue);
      throwIfAborted(signal);
    }
    const pipe = selectUsbPipe(device, endpoint);
    await device.claimInterface(pipe.interfaceNumber);
    throwIfAborted(signal);
    if (endpoint.alternateSetting !== undefined || pipe.alternateSetting !== 0) {
      if (!device.selectAlternateInterface) throw new UnsupportedError("USB alternate selection unavailable");
      await device.selectAlternateInterface(pipe.interfaceNumber, pipe.alternateSetting);
      throwIfAborted(signal);
    }
    const adapter = new WebUsbAdapter(device, pipe, endpoint.pullMode === true);
    return await WebALLBlueChannel.create(
      adapter,
      endpoint.ringCapacity !== undefined ? { ringCapacity: endpoint.ringCapacity } : {},
    );
  } catch (error) {
    await device.close().catch(() => {});
    throw mapWebError(error, "Failed to open WebUSB channel");
  }
}

export async function listWebUsbDevices(): Promise<ALLBlueDevice[]> {
  const usb = getWebNavigator().usb;
  if (!usb) {
    return [];
  }
  const devices = await usb.getDevices();
  return devices.map(usbDeviceToALLBlueDevice);
}
