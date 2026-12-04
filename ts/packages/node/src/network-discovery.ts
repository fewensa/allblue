import { netDevice, type ALLBlueDevice, type NetDetail, type NetDiscoveryOptions } from "@allbluex/core";
import { addon, StreamKind } from "./binding.js";
import type { Subscription } from "./stream.js";

const targets = ["subnetBroadcast", "globalBroadcast", "multicast", "unicast", "directedBroadcast", "hostSweep"];

export function networkDiscovery(sink: Subscription<ALLBlueDevice>, net?: NetDiscoveryOptions,
  filter?: (device: ALLBlueDevice) => boolean, interactive = false) {
  const udpProbes = net?.udpProbes?.map(probe => {
    const target = typeof probe.target === "string" ? { kind: "unicast", host: probe.target } : probe.target;
    return {
      ...probe, target: targets.indexOf(target.kind), intervalMs: probe.intervalMs ?? 1000,
      responsePort: probe.localPort ?? probe.responsePort,
      host: "cidr" in target ? target.cidr : "host" in target ? target.host : undefined,
      maxHosts: "maxHosts" in target ? target.maxHosts : undefined,
    };
  });
  const defer = !!(net?.stopUdpOnFirstMatch && filter);
  const options = { ...net, udpProbes, repeatResponses: +(net?.deduplicateResponses === false),
    stopUdpOnFirstMatch: +(net?.stopUdpOnFirstMatch ?? false), deferUdpMatch: +defer, interactive: +interactive };
  let accepted = false;
  const token = addon().observe<NetDetail | Error | null>(StreamKind.Net, null, options, detail => {
    if (sink.done) return;
    if (detail === null) return sink.finish();
    if (detail instanceof Error) return sink.fail(detail);
    try {
      const probe = detail.protocol === "udp" && detail.serviceType === undefined;
      if (probe && accepted) return;
      const device = netDevice(detail);
      if (filter && !filter(device)) return;
      if (sink.done) return;
      if (defer && probe) {
        addon().acceptUdp(token);
        accepted = true;
      }
      sink.push(device);
    } catch (error) { sink.fail(error); }
  });
  return () => addon().stop(token);
}
