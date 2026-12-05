import { throwIfAborted, openCustomEndpoint, type ALLBlueChannel, type CustomEndpoint, type OpenOptions,
  type ClassicAccessories, type BleEndpoint, type NetInterface, transports, type ALLBlueNamespace, type ALLBlueDevice, abortable } from "@allbluex/core";
import { nativeAccess } from "./access.js";
import { classicAccessories } from "./accessory.js";
import { addon, nativeCall, Op, StreamKind } from "./binding.js";
import { ble, NodeBleChannel } from "./ble.js";
import { NodeALLBlueChannel } from "./channel.js";
import { controlledOpen } from "./controlled-open.js";
import { interactiveDiscovery } from "./discovery-access.js";
import { discoveryState } from "./discovery-state.js";
import { type NativeEndpoint } from "./endpoint.js";
import { networkDiscovery } from "./network-discovery.js";
import { stream } from "./stream.js";
import { toDevice, type RawDevice } from "./device.js";
import { resolveLibrary, resolveLocalLibrary } from "./resolver.js";
import { supportedTransports as decodeTransports, supportsTransport as containsTransport, type Transport } from "@allbluex/core";

let loaded: Promise<void> | undefined;
let ready = false;
function bind(path: string) {
  addon().load(path);
  ready = true;
}

export function supportedTransports() {
  if (!ready) {
    const path = resolveLocalLibrary();
    if (!path) return decodeTransports();
    bind(path);
    loaded ??= Promise.resolve();
  }
  return decodeTransports(addon().supportedTransports?.() ?? 0);
}

export function supportsTransport(kind: Transport) {
  return containsTransport(kind, supportedTransports());
}

export function load() {
  return loaded ??= resolveLibrary().then(bind).catch(error => {
    loaded = undefined;
    throw error;
  });
}
export async function openCustomLoopback() {
  await load();
  return new NodeALLBlueChannel(await nativeCall(() => addon().run(Op.Loopback, null, null, 0)));
}
function open(endpoint: BleEndpoint, options?: OpenOptions): Promise<NodeBleChannel>;
function open(endpoint: NativeEndpoint, options?: OpenOptions): Promise<NodeALLBlueChannel>;
function open(endpoint: CustomEndpoint, options?: OpenOptions): Promise<ALLBlueChannel>;
function open(endpoint: NativeEndpoint | CustomEndpoint, options?: OpenOptions) {
  if (endpoint.transport === "custom") return openCustomEndpoint(endpoint, options);
  return controlledOpen(load, endpoint, options, handle =>
    endpoint.transport === "ble" ? new NodeBleChannel(handle) : new NodeALLBlueChannel(handle));
}
export const ALLBlue: Omit<ALLBlueNamespace<NodeALLBlueChannel, NativeEndpoint>, "open"> &
  ReturnType<typeof discoveryState> & ReturnType<typeof nativeAccess> & {
    open: typeof open;
    supportedTransports: typeof supportedTransports;
    supportsTransport: typeof supportsTransport;
    ble: typeof ble;
    classic: ClassicAccessories;
    net: { interfaces(): Promise<NetInterface[]> };
  } = {
  supportedTransports,
  supportsTransport,
  ...discoveryState(load),
  ...nativeAccess(load),
  classic: classicAccessories(load),
  net: { async interfaces() { await load(); return nativeCall(async () => addon().netInterfaces()); } },
  ble,
  open,
  devices({ transport = "all", filter, signal } = {}) {
    return abortable(signal, async () => {
      await load();
      throwIfAborted(signal);
      const devices = await nativeCall(() => addon().run(Op.Devices, null, transports[transport], 0));
      throwIfAborted(signal);
      return devices.map(toDevice).filter(device => filter?.(device) ?? true);
    });
  },
  discover({ net, classic, transport = net ? "net" : "all", filter, signal, interactive } = {}) {
    return stream<ALLBlueDevice>(signal, async sink => {
      await load();
      if (sink.done) return () => {};
      if (transport === "net") return networkDiscovery(sink, net, filter, interactive);
      if (interactive && !classic) return interactiveDiscovery(sink, transport, filter);
      const token = addon().observe<RawDevice | null>(classic ? StreamKind.Classic : StreamKind.Discover, null,
        classic ? +(classic.includeCached !== false) : transports[transport], raw => {
        if (raw === null) { sink.finish(); return; }
        if (sink.done) return;
        try {
          const device = toDevice(raw);
          if (filter?.(device) ?? true) sink.push(device);
        } catch (error) { sink.fail(error); }
      });
      return () => addon().stop(token);
    });
  },
};
