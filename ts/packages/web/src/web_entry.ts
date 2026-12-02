import {
  UnsupportedError,
  type ALLBlueDevice,
  type ALLBlueNamespace,
  type DeviceOptions,
  type Endpoint,
  type SignalOptions,
} from "@allbluex/core";
import type { WebALLBlueChannel } from "./web_channel.js";
import { listWebBleDevices, openWebBle } from "./ble_web.js";
import { listWebSerialDevices, openWebSerial, serialPortToALLBlueDevice } from "./serial_web.js";
import { listWebUsbDevices, openWebUsb, usbDeviceToALLBlueDevice } from "./usb_web.js";
import {
  getWebNavigator,
  raceAbort,
  type WebSerialPort,
  type WebUsbConnectionEvent,
} from "./web_types.js";

async function collectDevices({ transport = "all", filter, signal }: DeviceOptions = {}): Promise<
  ALLBlueDevice[]
> {
  signal?.throwIfAborted();
  const batches: Array<Promise<ALLBlueDevice[]>> = [];
  if (transport === "all" || transport === "ble") {
    batches.push(listWebBleDevices());
  }
  if (transport === "all" || transport === "usb") {
    batches.push(listWebUsbDevices());
  }
  if (transport === "all" || transport === "serial") {
    batches.push(listWebSerialDevices());
  }
  const results = await raceAbort(signal, Promise.all(batches));
  const combined = results.flat();
  return filter ? combined.filter(filter) : combined;
}

function discoverDevices({ transport = "all", filter, signal }: DeviceOptions = {}): ReadableStream<ALLBlueDevice> {
  let closed = false;
  let onUsbConnect: ((event: WebUsbConnectionEvent) => void) | undefined;
  let onSerialConnect: ((event: Event) => void) | undefined;
  let onAbort: (() => void) | undefined;

  const cleanup = () => {
    if (closed) {
      return;
    }
    closed = true;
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
        controller.error(signal.reason ?? new Error("Discovery aborted"));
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
          controller.error(signal?.reason ?? new Error("Discovery aborted"));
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
      if (filter !== undefined) query.filter = filter;
      if (signal !== undefined) query.signal = signal;
      void collectDevices(query).then(
        initial => {
          for (const device of initial) {
            emit(device);
          }
        },
        error => {
          if (!closed) {
            cleanup();
            try {
              controller.error(error);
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

async function openEndpoint(endpoint: Endpoint, options?: SignalOptions): Promise<WebALLBlueChannel> {
  switch (endpoint.transport) {
    case "ble":
      return openWebBle(endpoint, options?.signal);
    case "usb":
      return openWebUsb(endpoint, options?.signal);
    case "serial":
      return openWebSerial(endpoint, options?.signal);
    case "net": throw new UnsupportedError("Raw network sockets are unavailable in browsers");
    case "classic":
      throw new UnsupportedError(
        "Bluetooth Classic RFCOMM is not supported in browser Web APIs",
      );
  }
}

export const ALLBlue: ALLBlueNamespace<WebALLBlueChannel> = {
  open: openEndpoint,
  devices: collectDevices,
  discover: discoverDevices,
};
