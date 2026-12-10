import { AccessRequest, UnsupportedError, type ALLBlueDevice, type DeviceOptions, type SignalOptions, type Transport } from "@allbluex/core";
import { grantedDevices, prepareWebAccess, requireReady } from "./access.js";
import { advertisedDevice } from "./ble_web.js";
import { discoveryHost, type Source } from "./discovery-host.js";
import { serialPortToALLBlueDevice } from "./serial_web.js";
import { usbDeviceToALLBlueDevice } from "./usb_web.js";
import { getWebNavigator, mapWebError, supportsConnectionEvents, type WebBluetoothDevice, type WebNavigatorLike,
  type WebSerialPort, type WebUsbConnectionEvent, type WebUsbDevice } from "./web_types.js";

import { supportedTransports, unsupportedTransport } from "./capabilities.js";

const kinds: Source[] = ["ble", "usb", "serial"];
function chooser(nav: WebNavigatorLike, k: Source) {
  return k === "ble" ? nav.bluetooth?.requestDevice : k === "usb" ? nav.usb?.requestDevice : nav.serial?.requestPort;
}
function advertisements(nav: WebNavigatorLike) {
  const prototype = (globalThis as { BluetoothDevice?: { prototype?: Partial<WebBluetoothDevice> } }).BluetoothDevice?.prototype;
  return !!prototype?.watchAdvertisements || discoveryHost(nav).hasAdvertisementProvider;
}
function sources(nav: WebNavigatorLike, transport: Transport, inspectGranted = false) {
  const capabilities = supportedTransports();
  const available = kinds.filter(k => capabilities.has(k) && (transport === "all" || k === transport) && (
    inspectGranted || chooser(nav, k) || (k === "ble" ? nav.bluetooth?.getDevices && advertisements(nav) : supportsConnectionEvents(nav[k]))
  ));
  if (!available.length) throw new UnsupportedError(unsupportedTransport(transport));
  return available;
}
export function isDiscovering(transport: Transport = "all") {
  const nav = getWebNavigator();
  sources(nav, transport);
  return discoveryHost(nav).current(transport);
}
export function watchDiscoveryState(transport: Transport = "all", options: SignalOptions = {}) {
  const nav = getWebNavigator();
  sources(nav, transport);
  return discoveryHost(nav).watch(transport, options);
}
async function select(kind: Source, signal: AbortSignal) {
  const result = await prepareWebAccess(AccessRequest.select({ transport: kind }), "request", { signal });
  const ep = requireReady(result);
  switch (ep.transport) {
    case "ble": return advertisedDevice(ep.device as WebBluetoothDevice);
    case "usb": return usbDeviceToALLBlueDevice(ep.device as WebUsbDevice);
    case "serial": return serialPortToALLBlueDevice(ep.port as WebSerialPort);
    default: throw new UnsupportedError("Browser cannot select this transport");
  }
}

export function discoverDevices({ net, transport = net ? "net" : "all", interactive, filter, signal }: DeviceOptions = {}): ReadableStream<ALLBlueDevice> {
  const nav = getWebNavigator(), host = discoveryHost(nav);
  let stop = () => {};
  return new ReadableStream({
    start(sink) {
      if (signal?.aborted) return sink.close();
      let done = false;
      const lifetime = new AbortController();
      const releases: Array<() => void> = [];
      const finish = (error?: unknown) => {
        if (done) return;
        stop();
        if (error === undefined) sink.close();
        else sink.error(mapWebError(error, "Browser discovery failed"));
      };
      const abort = () => finish();
      stop = () => {
        done = true;
        lifetime.abort();
        signal?.removeEventListener("abort", abort);
        for (const release of releases) release();
      };
      signal?.addEventListener("abort", abort, { once: true });
      const emit = (row: ALLBlueDevice) => {
        if (done) return;
        try { if (!filter || filter(row)) sink.enqueue(row); } catch (error) { finish(error); }
      };
      const use = (lease: ReturnType<typeof host.subscribe>) => {
        if (done) lease.release();
        else releases.push(lease.release);
        return lease.ready;
      };
      async function start(kind: Source): Promise<boolean> {
        if (interactive && transport === kind && chooser(nav, kind) && globalThis.isSecureContext !== false) {
          await use(host.subscribe(host.chooser[kind], kind, emit, async (publish, scope) => {
            const row = await select(kind, scope);
            if (row) publish(row);
          }, true));
          return false;
        }
        let live = false;
        if (kind === "usb" && supportsConnectionEvents(nav.usb)) {
          const api = nav.usb;
          void use(host.subscribe(api, kind, emit, (publish, scope) => {
            const event = (e: WebUsbConnectionEvent) => publish(usbDeviceToALLBlueDevice(e.device));
            api.addEventListener("connect", event);
            scope.addEventListener("abort", () => api.removeEventListener("connect", event), { once: true });
          })).catch(finish);
          live = true;
        }
        if (kind === "serial" && supportsConnectionEvents(nav.serial)) {
          const api = nav.serial;
          void use(host.subscribe(api, kind, emit, (publish, scope) => {
            const event = (e: Event) => {
              const port = e.target as WebSerialPort | null;
              if (port?.getInfo) publish(serialPortToALLBlueDevice(port));
            };
            api.addEventListener("connect", event);
            scope.addEventListener("abort", () => api.removeEventListener("connect", event), { once: true });
          })).catch(finish);
          live = true;
        }
        const rows = await grantedDevices({ transport: kind, signal: lifetime.signal });
        if (done) return false;
        const watching: Promise<void>[] = [];
        for (const device of rows ?? []) {
          const ep = device.toEndpoint();
          if (ep.transport === "ble") {
            const source = ep.device as WebBluetoothDevice;
            if (source.watchAdvertisements) {
              host.hasAdvertisementProvider = true;
              live = true;
              watching.push(use(host.subscribe(source, kind, emit, (publish, scope) => {
                const event = (e: Event) => {
                  const row = advertisedDevice(source, e);
                  if (row) publish(row);
                };
                source.addEventListener("advertisementreceived", event);
                scope.addEventListener("abort", () => source.removeEventListener("advertisementreceived", event), { once: true });
                return source.watchAdvertisements!({ signal: scope });
              })));
            }
          }
          emit(device);
        }
        await Promise.all(watching);
        if (!live && kind === "ble" && rows?.length === 0 && advertisements(nav)) return false;
        if (!live && transport !== "all" && !done) throw new UnsupportedError("Browser has no active " + kind + " monitor for this selection");
        return live;
      }
      void (async () => {
        const available = sources(nav, transport, true);
        const live = await Promise.all(available.map(start));
        if (!live.some(Boolean)) {
          finish();
        }
      })().catch(finish);
    },
    cancel() { stop(); },
  });
}
