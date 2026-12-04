import { nativeAccess } from "./access.js";
import { classicAccessories } from "./accessory.js";
import { throwIfAborted, netDevice, type OpenOptions, type ClassicAccessories, type BleEndpoint, type NetDetail, transports, type ALLBlueNamespace, type ALLBlueDevice, abortable } from "@allbluex/core";
import { addon, nativeCall, Op, StreamKind } from "./binding.js";
import { ble, NodeBleChannel } from "./ble.js";
import { NodeALLBlueChannel } from "./channel.js";
import { controlledOpen } from "./controlled-open.js";
import { discoveryState } from "./discovery-state.js";
import { type NativeEndpoint } from "./endpoint.js";
import { stream } from "./stream.js";
import { toDevice, type RawDevice } from "./device.js";
import { resolveLibrary } from "./resolver.js";

let loaded: Promise<void> | undefined;
export function load() {
  return loaded ??= resolveLibrary().then(path => addon().load(path)).catch(error => {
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
function open(endpoint: NativeEndpoint, options?: OpenOptions) {
  return controlledOpen(load, endpoint, options, handle =>
    endpoint.transport === "ble" ? new NodeBleChannel(handle) : new NodeALLBlueChannel(handle));
}
export const ALLBlue: Omit<ALLBlueNamespace<NodeALLBlueChannel, NativeEndpoint>, "open"> &
  ReturnType<typeof discoveryState> & ReturnType<typeof nativeAccess> & { open: typeof open; ble: typeof ble; classic: ClassicAccessories } = {
  ...discoveryState(load),
  ...nativeAccess(load),
  classic: classicAccessories(load),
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
  discover({ net, classic, transport = net ? "net" : "all", filter, signal } = {}) {
    return stream<ALLBlueDevice>(signal, async sink => {
      await load();
      if (sink.done) return () => {};
      if (transport === "net") {
        const udpProbes = net?.udpProbes?.map(probe => {
          const target = typeof probe.target === "string" ? { kind: "unicast", host: probe.target } : probe.target;
          return { ...probe, responsePort: probe.localPort ?? probe.responsePort, intervalMs: probe.intervalMs ?? 1000, target: ["subnetBroadcast", "globalBroadcast", "multicast", "unicast"].indexOf(target.kind),
            host: "host" in target ? target.host : undefined };
        });
        const token = addon().observe<NetDetail>(StreamKind.Net, null, { ...net, udpProbes, repeatResponses: +(net?.deduplicateResponses === false) }, detail => {
          if (sink.done) return;
          try {
            const device = netDevice(detail);
            if (filter?.(device) ?? true) sink.push(device);
          } catch (error) { sink.fail(error); }
        });
        return () => addon().stop(token);
      }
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
