import {
  DisconnectedError,
  UnsupportedError,
  type ALLBlueChannel,
  type ALLBlueDevice,
  type SerialEndpoint,
  type WriteMode,
} from "@allbluex/core";
import {
  WebALLBlueChannel,
  type WebTransportAdapter,
  type WebTransportCallbacks,
} from "./web_channel.js";
import {
  getWebNavigator,
  mapWebError,
  raceAbort,
  type WebSerialOpenOptions,
  type WebSerialPort,
} from "./web_types.js";

const DEFAULT_SERIAL_MAX_PACKET = 16384;
const portIds = new WeakMap<WebSerialPort, string>();
let nextPortSeq = 1;

function serialPortId(port: WebSerialPort): string {
  const existing = portIds.get(port);
  if (existing) {
    return existing;
  }
  const info = port.getInfo();
  const suffix =
    info.usbVendorId !== undefined && info.usbProductId !== undefined
      ? `${info.usbVendorId.toString(16).padStart(4, "0")}:${info.usbProductId
          .toString(16)
          .padStart(4, "0")}`
      : `port-${nextPortSeq++}`;
  const id = `webserial:${suffix}`;
  portIds.set(port, id);
  return id;
}

export function serialPortToALLBlueDevice(port: WebSerialPort): ALLBlueDevice {
  const info = port.getInfo();
  const id = serialPortId(port);
  const detail: {
    readonly kind: "serial";
    readonly path: string;
    readonly vid?: number;
    readonly pid?: number;
  } = {
    kind: "serial",
    path: id,
    ...(info.usbVendorId !== undefined ? { vid: info.usbVendorId } : {}),
    ...(info.usbProductId !== undefined ? { pid: info.usbProductId } : {}),
  };
  return {
    id,
    name: id,
    transport: "serial",
    detail,
    toEndpoint: () => ({
      transport: "serial",
      path: id,
      ...(info.usbVendorId !== undefined ? { vid: info.usbVendorId } : {}),
      ...(info.usbProductId !== undefined ? { pid: info.usbProductId } : {}),
    }),
  };
}

class WebSerialAdapter implements WebTransportAdapter {
  readonly initialMaxPacketSize = DEFAULT_SERIAL_MAX_PACKET;
  readonly defaultWriteMode: WriteMode = "chunked";

  private reader: ReadableStreamDefaultReader<Uint8Array> | undefined;
  private writer: WritableStreamDefaultWriter<Uint8Array> | undefined;
  private onDisconnectEvent: ((event: Event) => void) | undefined;
  private closed = false;

  constructor(private readonly port: WebSerialPort) {}

  async start(callbacks: WebTransportCallbacks): Promise<void> {
    const serial = getWebNavigator().serial;
    if (serial?.addEventListener) {
      this.onDisconnectEvent = event => {
        if (event.target === (this.port as unknown)) {
          this.closed = true;
          callbacks.onDisconnected();
        }
      };
      serial.addEventListener("disconnect", this.onDisconnectEvent);
    }

    if (this.port.writable) {
      this.writer = this.port.writable.getWriter();
    }
    if (this.port.readable) {
      this.reader = this.port.readable.getReader();
      void this.pumpReads(this.reader, callbacks);
    }
  }

  private async pumpReads(
    reader: ReadableStreamDefaultReader<Uint8Array>,
    callbacks: WebTransportCallbacks,
  ): Promise<void> {
    try {
      while (!this.closed) {
        const next = await reader.read();
        if (next.done) {
          break;
        }
        if (next.value && next.value.byteLength > 0) {
          callbacks.onData(next.value);
        }
      }
    } catch {
      // Fall through to disconnect notification.
    } finally {
      reader.releaseLock();
      if (!this.closed) {
        this.closed = true;
        callbacks.onDisconnected();
      }
    }
  }

  async sendPacket(slice: Uint8Array, signal?: AbortSignal): Promise<void> {
    if (this.closed || !this.writer) {
      throw new DisconnectedError("Web Serial port is not writable");
    }
    try {
      await raceAbort(signal, this.writer.ready);
      const copy = new Uint8Array(slice.byteLength);
      copy.set(slice);
      await raceAbort(signal, this.writer.write(copy));
    } catch (error) {
      throw mapWebError(error, "Web Serial write failed");
    }
  }

  async close(): Promise<void> {
    if (this.closed) {
      return;
    }
    this.closed = true;
    const serial = getWebNavigator().serial;
    if (this.onDisconnectEvent && serial?.removeEventListener) {
      serial.removeEventListener("disconnect", this.onDisconnectEvent);
    }
    if (this.reader) {
      await this.reader.cancel().catch(() => {});
      this.reader = undefined;
    }
    if (this.writer) {
      await this.writer.close().catch(() => {});
      try {
        this.writer.releaseLock();
      } catch {
        // Already released.
      }
      this.writer = undefined;
    }
    await this.port.close().catch(() => {});
  }
}

async function acquireSerialPort(
  endpoint: SerialEndpoint,
  signal?: AbortSignal,
): Promise<WebSerialPort> {
  const serial = getWebNavigator().serial;
  if (!serial) {
    throw new UnsupportedError("Web Serial API (navigator.serial) is unavailable");
  }
  const granted = await raceAbort(signal, serial.getPorts());
  const existing = granted.find(port => {
    const info = port.getInfo();
    if (endpoint.path && serialPortId(port) === endpoint.path) {
      return true;
    }
    if (endpoint.vid !== undefined || endpoint.pid !== undefined) {
      const vidOk = endpoint.vid === undefined || info.usbVendorId === endpoint.vid;
      const pidOk = endpoint.pid === undefined || info.usbProductId === endpoint.pid;
      return vidOk && pidOk;
    }
    return false;
  });
  if (existing) {
    return existing;
  }

  const filters: Array<{ usbVendorId?: number; usbProductId?: number }> = [];
  if (endpoint.vid !== undefined || endpoint.pid !== undefined) {
    const f: { usbVendorId?: number; usbProductId?: number } = {};
    if (endpoint.vid !== undefined) f.usbVendorId = endpoint.vid;
    if (endpoint.pid !== undefined) f.usbProductId = endpoint.pid;
    filters.push(f);
  }
  try {
    return await raceAbort(
      signal,
      serial.requestPort(filters.length > 0 ? { filters } : undefined),
    );
  } catch (error) {
    throw mapWebError(error, "Web Serial port selection failed");
  }
}

export async function openWebSerial(
  endpoint: SerialEndpoint,
  signal?: AbortSignal,
): Promise<ALLBlueChannel> {
  const port = await acquireSerialPort(endpoint, signal);
  const openOpts: WebSerialOpenOptions = {
    baudRate: endpoint.baudRate ?? 115200,
    dataBits: endpoint.dataBits === 7 ? 7 : 8,
    stopBits: endpoint.stopBits === 2 ? 2 : 1,
    parity: endpoint.parity ?? "none",
    flowControl: endpoint.flowControl === "rts-cts" ? "hardware" : "none",
  };
  try {
    await raceAbort(signal, port.open(openOpts));
    const adapter = new WebSerialAdapter(port);
    return await WebALLBlueChannel.create(
      adapter,
      endpoint.ringCapacity !== undefined ? { ringCapacity: endpoint.ringCapacity } : {},
    );
  } catch (error) {
    await port.close().catch(() => {});
    throw mapWebError(error, "Failed to open Web Serial port");
  }
}

export async function listWebSerialDevices(): Promise<ALLBlueDevice[]> {
  const serial = getWebNavigator().serial;
  if (!serial) {
    return [];
  }
  const ports = await serial.getPorts();
  return ports.map(serialPortToALLBlueDevice);
}
