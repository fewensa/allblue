import { netDevice, type NetDetail, transports, type ALLBlueNamespace, type ALLBlueDevice } from "@allbluex/core";
import { addon, nativeCall, Op, StreamKind } from "./binding.js";
import { NodeALLBlueChannel } from "./channel.js";
import { nativeEndpoint } from "./endpoint.js";
import { abortable } from "./abort.js";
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
export const ALLBlue: ALLBlueNamespace<NodeALLBlueChannel> = {
  open(endpoint, { signal } = {}) {
    return abortable(signal, async () => {
      await load();
      signal?.throwIfAborted();
      return new NodeALLBlueChannel(await nativeCall(() => addon().run(Op.Open, null, nativeEndpoint(endpoint), 0)));
    }, undefined, ch => ch.close());
  },
  devices({ transport = "all", filter, signal } = {}) {
    return abortable(signal, async () => {
      await load();
      signal?.throwIfAborted();
      const devices = await nativeCall(() => addon().run(Op.Devices, null, transports[transport], 0));
      signal?.throwIfAborted();
      return devices.map(toDevice).filter(device => filter?.(device) ?? true);
    });
  },
  discover({ net, transport = net ? "net" : "all", filter, signal } = {}) {
    return stream<ALLBlueDevice>(signal, async sink => {
      await load();
      if (sink.done) return () => {};
      if (transport === "net") {
        const udpProbes = net?.udpProbes?.map(probe => {
          const target = typeof probe.target === "string" ? { kind: "unicast", host: probe.target } : probe.target;
          return { ...probe, intervalMs: probe.intervalMs ?? 1000, target: ["subnetBroadcast", "globalBroadcast", "multicast", "unicast"].indexOf(target.kind),
            host: "host" in target ? target.host : undefined };
        });
        const token = addon().observe<NetDetail>(StreamKind.Net, null, { ...net, udpProbes }, detail => {
          if (sink.done) return;
          try {
            const device = netDevice(detail);
            if (filter?.(device) ?? true) sink.push(device);
          } catch (error) { sink.fail(error); }
        });
        return () => addon().stop(token);
      }
      const token = addon().observe<RawDevice>(StreamKind.Discover, null, transports[transport], raw => {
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
