import {
  DisconnectedError,
  IoError,
  InvalidArgumentError,
  NotFoundError,
  UnsupportedError,
  type ALLBlueDevice,
  type UsbEndpoint,
  type WriteMode,
} from "@allbluex/core";
import {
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

  private closed = false;
  private reading = false;
  private callbacks?: WebTransportCallbacks;
  private onDisconnectEvent: ((event: WebUsbConnectionEvent) => void) | undefined;

  constructor(
    private readonly device: WebUsbDevice,
    private readonly pipe: SelectedUsbPipe,
    readonly pullMode: boolean,
  ) {}

  async start(callbacks: WebTransportCallbacks): Promise<void> {
    this.callbacks = callbacks;
    const usb = getWebNavigator().usb;
    if (usb?.addEventListener) {
      this.onDisconnectEvent = event => {
        if (event.device === this.device) {
          this.closed = true;
          callbacks.onDisconnected();
        }
      };
      usb.addEventListener("disconnect", this.onDisconnectEvent);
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
        if (mapped instanceof DisconnectedError) callbacks.onDisconnected();
        else callbacks.onReadError(mapped);
      }
      return;
    } finally {
      this.reading = false;
    }
    if (!this.pullMode) this.requestRead();
  }

  async sendPacket(slice: Uint8Array, signal?: AbortSignal): Promise<void> {
    if (this.closed) {
      throw new DisconnectedError("WebUSB device closed");
    }
    try {
      const result = await raceAbort(
        signal,
        this.device.transferOut(this.pipe.outEndpoint.endpointNumber, toArrayBuffer(slice)),
      );
      if (result.status !== "ok") {
        if (result.status === "stall") {
          await this.device.clearHalt?.("out", this.pipe.outEndpoint.endpointNumber).catch(() => {});
        }
        throw new IoError(`WebUSB transferOut failed with status ${result.status}`);
      }
    } catch (error) {
      throw mapWebError(error, "WebUSB transferOut failed");
    }
  }

  async close(): Promise<void> {
    if (this.closed) {
      return;
    }
    this.closed = true;
    const usb = getWebNavigator().usb;
    if (this.onDisconnectEvent && usb?.removeEventListener) {
      usb.removeEventListener("disconnect", this.onDisconnectEvent);
    }
    await this.device.releaseInterface(this.pipe.interfaceNumber).catch(() => {});
    await this.device.close().catch(() => {});
  }
}

export function usbDeviceToALLBlueDevice(device: WebUsbDevice): ALLBlueDevice {
  const firstIface = device.configuration?.interfaces?.[0]?.interfaceNumber;
  const serial = device.serialNumber ?? undefined;
  const id = `usb:${device.vendorId.toString(16).padStart(4, "0")}:${device.productId
    .toString(16)
    .padStart(4, "0")}${serial ? `:${serial}` : ""}`;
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
    name: device.productName ?? null,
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

async function acquireUsbDevice(
  endpoint: UsbEndpoint,
  signal?: AbortSignal,
): Promise<WebUsbDevice> {
  if (endpoint.device !== undefined) {
    const device = endpoint.device as Partial<WebUsbDevice> | null;
    if (!device || typeof device.open !== "function" ||
        (endpoint.vid !== undefined && device.vendorId !== endpoint.vid) ||
        (endpoint.pid !== undefined && device.productId !== endpoint.pid) ||
        (endpoint.serialNumber !== undefined && device.serialNumber !== endpoint.serialNumber)) {
      throw new InvalidArgumentError("USB handle does not match endpoint");
    }
    return device as WebUsbDevice;
  }
  const usb = getWebNavigator().usb;
  if (!usb) {
    throw new UnsupportedError("WebUSB API (navigator.usb) is unavailable");
  }
  if (endpoint.filters?.length) {
    try {
      return await raceAbort(signal, usb.requestDevice({ filters: endpoint.filters }));
    } catch (error) {
      throw mapWebError(error, "WebUSB device selection failed");
    }
  }
  if (endpoint.vid === undefined || endpoint.pid === undefined) {
    throw new InvalidArgumentError("Specify USB vid and pid, a device, or chooser filters");
  }
  const granted = await raceAbort(signal, usb.getDevices());
  const existing = granted.find(
    d =>
      d.vendorId === endpoint.vid &&
      d.productId === endpoint.pid &&
      (endpoint.serialNumber === undefined || d.serialNumber === endpoint.serialNumber),
  );
  if (existing) {
    return existing;
  }
  const filter: { vendorId: number; productId: number; serialNumber?: string } = {
    vendorId: endpoint.vid,
    productId: endpoint.pid,
  };
  if (endpoint.serialNumber !== undefined) {
    filter.serialNumber = endpoint.serialNumber;
  }
  try {
    return await raceAbort(signal, usb.requestDevice({ filters: [filter] }));
  } catch (error) {
    throw mapWebError(error, "WebUSB device selection failed");
  }
}

export async function openWebUsb(
  endpoint: UsbEndpoint,
  signal?: AbortSignal,
): Promise<WebALLBlueChannel> {
  const device = await acquireUsbDevice(endpoint, signal);
  try {
    if (!device.opened) {
      await raceAbort(signal, device.open());
    }
    if (!device.configuration || (endpoint.configurationValue !== undefined &&
        endpoint.configurationValue !== device.configuration.configurationValue)) {
      const configValue = endpoint.configurationValue ?? device.configurations?.[0]?.configurationValue ?? 1;
      await raceAbort(signal, device.selectConfiguration(configValue));
    }
    const pipe = selectUsbPipe(device, endpoint);
    await raceAbort(signal, device.claimInterface(pipe.interfaceNumber));
    if (endpoint.alternateSetting !== undefined || pipe.alternateSetting !== 0) {
      if (!device.selectAlternateInterface) throw new UnsupportedError("USB alternate selection unavailable");
      await raceAbort(signal, device.selectAlternateInterface(pipe.interfaceNumber, pipe.alternateSetting));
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
