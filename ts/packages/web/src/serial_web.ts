import { connectError } from "./open-attempt.js";
import {
  DisconnectedError,
  throwIfAborted,
  type ALLBlueDevice,
  type DisconnectReason,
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

export function serialPortId(port: WebSerialPort): string {
  const existing = portIds.get(port);
  if (existing) {
    return existing;
  }
  const id = `webserial:port-${crypto.randomUUID()}`;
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
      port,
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
  private stopWatchingDisconnect: (() => void) | undefined;
  private closed = false;
  private closing: Promise<void> | undefined;

  constructor(private readonly port: WebSerialPort) {}

  async start(callbacks: WebTransportCallbacks): Promise<void> {
    const serial = getWebNavigator().serial;
    if (serial?.addEventListener) {
      const onDisconnect = (event: Event) => {
        if (!this.closed && event.target === (this.port as unknown)) {
          void this.close().catch(() => {});
          callbacks.onDisconnected({ kind: "deviceRemoved" });
        }
      };
      serial.addEventListener("disconnect", onDisconnect);
      this.stopWatchingDisconnect = () => serial.removeEventListener?.("disconnect", onDisconnect);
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
    let reason: DisconnectReason | undefined;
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
    } catch (error) {
      reason = { kind: "transportError", message: mapWebError(error, "Web Serial read failed").message };
    } finally {
      reader.releaseLock();
      this.reader = undefined;
      if (!this.closed) {
        void this.close().catch(() => {});
        callbacks.onDisconnected(reason);
      }
    }
  }

  async sendPacket(slice: Uint8Array, signal?: AbortSignal, beforeSubmit?: AbortSignal): Promise<void> {
    if (this.closed || !this.writer) {
      throw new DisconnectedError("Web Serial port is not writable");
    }
    try {
      await raceAbort(beforeSubmit ?? signal, this.writer.ready);
      throwIfAborted(beforeSubmit);
      const copy = new Uint8Array(slice.byteLength);
      copy.set(slice);
      await raceAbort(signal, this.writer.write(copy));
    } catch (error) {
      throw mapWebError(error, "Web Serial write failed");
    }
  }

  close(): Promise<void> {
    return this.closing ??= this.closePort();
  }

  private async closePort(): Promise<void> {
    this.closed = true;
    this.stopWatchingDisconnect?.();
    this.stopWatchingDisconnect = undefined;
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

export async function openWebSerial(
  endpoint: SerialEndpoint,
  port: WebSerialPort,
  signal?: AbortSignal,
): Promise<WebALLBlueChannel> {
  const openOpts: WebSerialOpenOptions = {
    baudRate: endpoint.baudRate ?? 115200,
    dataBits: endpoint.dataBits === 7 ? 7 : 8,
    stopBits: endpoint.stopBits === 2 ? 2 : 1,
    parity: endpoint.parity ?? "none",
    flowControl: endpoint.flowControl === "rts-cts" ? "hardware" : "none",
  };
  try {
    await port.open(openOpts);
  } catch (error) {
    throw connectError(error, "Failed to open Web Serial port");
  }
  try {
    throwIfAborted(signal);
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
