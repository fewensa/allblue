import { DeviceUnavailableError, netError } from "./host-call.js";
import { DisconnectedError, InvalidArgumentError, IoError, TimeoutError, UnsupportedError } from "@allbluex/core";
import type { MiniAppNetApi, SocketMessage, UdpSocket } from "./net-host.js";
import { address, exactBuffer } from "./net-channel.js";
import { bindUdp, MiniAppTcpDriver, udpSocket } from "./net-sockets.js";
import type { NetDevice, NetDeviceOptions, NetDetail } from "./net-types.js";
import { size } from "./ring.js";
import { activity, requireDiscovery } from "./discovery-state.js";
import { readable } from "./streams.js";

function sighting(host: string, port: number, protocol: NetDetail["protocol"], rawProbeResponse: Uint8Array,
  bindWifi?: boolean): NetDevice {
  return {
    id: JSON.stringify([host, port]), name: null, transport: "net",
    detail: { kind: "net", host, port, protocol, rawProbeResponse },
    toEndpoint: () => protocol === "tcp" ? { transport: "net", protocol, host, port, ...(bindWifi !== undefined && { bindWifi }) }
      : { transport: "net", protocol, remoteHost: host, remotePort: port },
  };
}
export function discoverNet(api: MiniAppNetApi, { net = {}, signal, filter }: NetDeviceOptions) {
  const { udpProbes = [], tcpCandidates = [] } = net;
  let cancel = () => {};
  return readable<NetDevice>(sink => {
    if (signal?.aborted) return sink.close();
    const sockets = new Map<number, UdpSocket>();
    let finish: (() => void) | undefined;
    const started = () => { finish ??= activity(api).begin("net"); };
    const seen = new Set<string>();
    const cleanup: (() => void)[] = [];
    let stopped = false;
    const end = (error?: unknown) => {
      if (stopped) return;
      cancel();
      if (error === undefined) sink.close();
      else sink.error(error);
    };
    const abort = () => end();
    cancel = () => {
      if (stopped) return;
      stopped = true;
      signal?.removeEventListener("abort", abort);
      try { for (const dispose of cleanup.reverse()) dispose(); } finally { finish?.(); }
    };
    signal?.addEventListener("abort", abort);
    const publish = (device: NetDevice) => {
      if (stopped || seen.has(device.id) || (filter && !filter(device))) return;
      seen.add(device.id);
      sink.enqueue(device);
    };
    const receive = ({ message, remoteInfo }: SocketMessage) => {
      if (!remoteInfo || stopped) return;
      try { publish(sighting(remoteInfo.address, remoteInfo.port, "udp", new Uint8Array(message).slice())); }
      catch (error) { end(error); }
    };
    const failed = (error: unknown) => end(netError(error));
    const closed = () => end(new DisconnectedError("UDP discovery socket closed"));
    function receiver(port: number) {
      const existing = sockets.get(port);
      if (existing) return existing;
      const socket = udpSocket(api);
      sockets.set(port, socket);
      cleanup.push(() => {
        socket.offMessage?.(receive);
        socket.offError?.(failed);
        socket.offClose?.(closed);
        try { socket.close(); } catch { /* The host may already have closed it. */ }
      });
      socket.onMessage(receive);
      socket.onError(failed);
      socket.onClose(closed);
      bindUdp(socket, port, true);
      started();
      return socket;
    }
    try {
      requireDiscovery(api, "net");
      for (const probe of udpProbes) {
        const target = typeof probe.target === "string" ? probe.target :
          "host" in probe.target ? probe.target.host : undefined;
        if (!target) throw new UnsupportedError("The host requires an explicit broadcast address");
        address(target, probe.port);
        if (!(probe.payload instanceof Uint8Array)) throw new InvalidArgumentError("UDP probes need a byte payload");
        if (probe.intervalMs !== undefined) size(probe.intervalMs, 1);
        const socket = receiver(probe.responsePort ?? 0);
        const send = () => {
          if (stopped) return;
          try {
            const sent = socket.send({ address: target, port: probe.port, message: exactBuffer(probe.payload) });
            Promise.resolve(sent).catch(failed);
          } catch (error) { failed(error); }
        };
        send();
        if (stopped) return;
        if (probe.intervalMs !== undefined) {
          const timer = setInterval(send, probe.intervalMs);
          cleanup.push(() => clearInterval(timer));
        }
      }
      if (!tcpCandidates.length) { if (!udpProbes.length) end(); return; }
      if (!api.createTCPSocket) throw new UnsupportedError("TCP candidates require createTCPSocket");
      const controller = new AbortController();
      cleanup.push(() => controller.abort());
      let next = 0;
      async function probeCandidates() {
        while (!stopped && next < tcpCandidates.length) {
          const candidate = tcpCandidates[next++];
          try {
            const channel = await MiniAppTcpDriver.open(api, { ...candidate, transport: "net", protocol: "tcp" },
              { signal: controller.signal });
            await channel.close();
          } catch (error) {
            if (stopped) return;
            if (error instanceof TimeoutError || error instanceof DisconnectedError ||
                error instanceof DeviceUnavailableError || error instanceof IoError) continue;
            throw error;
          }
          publish(sighting(candidate.host, candidate.port, "tcp", new Uint8Array(), candidate.bindWifi));
        }
      }
      started();
      const workers = Array.from({ length: Math.min(4, tcpCandidates.length) }, probeCandidates);
      void Promise.all(workers).then(() => { if (!udpProbes.length) end(); }, end);
    } catch (error) { failed(error); }
  }, () => cancel());
}
