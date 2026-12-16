import { DeviceUnavailableError, netError } from "./host-call.js";
import { ALLBlueError, CancelledError, DisconnectedError, InvalidArgumentError, IoError, PermissionError, TimeoutError, UnsupportedError } from "@allbluex/core";
import type { MiniAppNetApi, SocketMessage, UdpSocket } from "./net-host.js";
import { address, exactBuffer } from "./net-channel.js";
import { browseLocalServices } from "./net-mdns.js";
import { bindUdp, MiniAppTcpDriver, udpSocket } from "./net-sockets.js";
import type { NetDevice, NetDeviceOptions, NetDetail } from "./net-types.js";
import { probeTargets, milliseconds } from "./probe-targets.js";
import { size } from "./ring.js";
import { activity, requireDiscovery } from "./discovery-state.js";
import { readable } from "./streams.js";

const UDP_STAGGER_STEP_MS = 20;
const UDP_STAGGER_MAX_MS = 100;

interface PreparedUdpProbe {
  localPort: number;
  port: number;
  targets: string[];
  payload: Uint8Array;
  sweep: boolean;
  delay: number;
  interval: number | undefined;
}

function payloadKey(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i++) out += bytes[i].toString(16).padStart(2, "0");
  return out;
}

function isFatalUdpSendError(translated: ALLBlueError, raw: unknown): boolean {
  if (translated instanceof PermissionError || translated instanceof UnsupportedError ||
      translated instanceof DisconnectedError || translated instanceof InvalidArgumentError ||
      translated instanceof CancelledError) {
    return true;
  }
  const info = raw as { errMsg?: string; message?: string } | null;
  const message = info?.errMsg ?? info?.message ?? String(raw);
  return /\b(?:eperm|ebadf|enotsock)\b|operation not permitted|bad file descriptor|not a socket/i.test(message);
}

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
  const { udpProbes = [], tcpCandidates = [], mdnsServiceTypes = [] } = net;
  let cancel = () => {};
  return readable<NetDevice>(sink => {
    if (signal?.aborted) return sink.close();
    const sockets = new Map<number, UdpSocket>();
    const udpCleanup: (() => void)[] = [];
    let udpStopped = false;
    let tcpFinished = !tcpCandidates.length;
    let mdnsFinished = !mdnsServiceTypes.length;
    const stopUdp = () => {
      udpStopped = true;
      for (const dispose of udpCleanup.splice(0).reverse()) dispose();
      sockets.clear();
    };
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
    const settled = () => {
      if (!tcpFinished || !mdnsFinished) return;
      if (!udpProbes.length) end();
      else if (udpStopped) finish?.();
    };
    cancel = () => {
      if (stopped) return;
      stopped = true;
      signal?.removeEventListener("abort", abort);
      try {
        stopUdp();
        for (const dispose of cleanup.reverse()) dispose();
      } finally { finish?.(); }
    };
    signal?.addEventListener("abort", abort);
    const publish = (device: NetDevice) => {
      if (stopped || (net.deduplicateResponses !== false && seen.has(device.id)) ||
          (filter && !filter(device))) return false;
      if (stopped) return false;
      seen.add(device.id);
      sink.enqueue(device);
      return true;
    };
    const receive = ({ message, remoteInfo }: SocketMessage) => {
      if (!remoteInfo || udpStopped || remoteInfo.address.includes("\0")) return;
      try {
        const accepted = publish(sighting(remoteInfo.address, remoteInfo.port, "udp", new Uint8Array(message).slice()));
        if (accepted && net.stopUdpOnFirstMatch) {
          stopUdp();
          settled();
        }
      }
      catch (error) { end(error); }
    };
    const failed = (error: unknown) => end(netError(error));
    const udpFailed = (error: unknown) => { if (!udpStopped) failed(error); };
    const closed = () => !udpStopped && end(new DisconnectedError("UDP discovery socket closed"));
    function receiver(port: number) {
      const existing = sockets.get(port);
      if (existing) return existing;
      const socket = udpSocket(api);
      sockets.set(port, socket);
      udpCleanup.push(() => {
        socket.offMessage?.(receive);
        socket.offError?.(udpFailed);
        socket.offClose?.(closed);
        try { socket.close(); } catch { /* The host may already have closed it. */ }
      });
      socket.onMessage(receive);
      socket.onError(udpFailed);
      socket.onClose(closed);
      bindUdp(socket, port, true);
      started();
      return socket;
    }
    try {
      if (net.bind && Object.keys(net.bind).length) {
        throw new UnsupportedError("MiniApp discovery sockets cannot select a network interface");
      }
      requireDiscovery(api, "net");
      if (mdnsServiceTypes.length) {
        if (net.mdnsDestination) throw new UnsupportedError("MiniApp DNS-SD uses the host's discovery destination");
        const controller = new AbortController();
        cleanup.push(() => controller.abort());
        const scan = browseLocalServices(api, mdnsServiceTypes, controller.signal, device => {
          try { publish(device); } catch (error) { end(error); }
        }, started);
        void scan.then(() => { mdnsFinished = true; settled(); }, failed);
      }
      const prepared: PreparedUdpProbe[] = [];
      const dedup = new Map<string, PreparedUdpProbe>();
      for (const probe of udpProbes) {
        const targets = probeTargets(probe.target);
        address(targets[0], probe.port);
        if (!(probe.payload instanceof Uint8Array)) throw new InvalidArgumentError("UDP probes need a byte payload");
        const delay = milliseconds(probe.startAfterMs ?? 0);
        const sweep = typeof probe.target === "object" && probe.target.kind === "hostSweep";
        const interval = probe.intervalMs === undefined ? undefined : milliseconds(probe.intervalMs, sweep ? 25 : 1);
        const localPort = probe.localPort ?? probe.responsePort ?? 0;
        const payload = probe.payload.slice();
        const key = `${localPort}\0${sweep ? 1 : 0}\0${targets.join("\0")}\0${probe.port}\0${payloadKey(payload)}`;
        const existing = dedup.get(key);
        if (existing) {
          existing.delay = Math.min(existing.delay, delay);
          existing.interval = existing.interval === undefined ? interval
            : interval === undefined ? existing.interval
            : Math.min(existing.interval, interval);
          continue;
        }
        const entry: PreparedUdpProbe = { localPort, port: probe.port, targets, payload, sweep, delay, interval };
        dedup.set(key, entry);
        prepared.push(entry);
      }
      const totalTargets = prepared.reduce((sum, entry) => sum + entry.targets.length, 0);
      const targetState: Array<"pending" | "ok" | "failed"> = Array.from({ length: totalTargets }, () => "pending");
      let failedTargets = 0;
      const markOk = (index: number) => {
        if (targetState[index] === "failed") failedTargets--;
        targetState[index] = "ok";
      };
      const handleSendError = (index: number, error: unknown) => {
        if (udpStopped) return;
        const translated = netError(error);
        if (isFatalUdpSendError(translated, error)) {
          udpFailed(translated);
          return;
        }
        if (targetState[index] !== "failed") {
          targetState[index] = "failed";
          failedTargets++;
        }
        if (failedTargets >= totalTargets) udpFailed(translated);
      };
      let targetOffset = 0;
      let zeroDelayIndex = 0;
      for (const probe of prepared) {
        const baseIndex = targetOffset;
        targetOffset += probe.targets.length;
        const effectiveDelay = probe.delay === 0
          ? Math.min(zeroDelayIndex++ * UDP_STAGGER_STEP_MS, UDP_STAGGER_MAX_MS)
          : probe.delay;
        let cursor = 0;
        const deadline = Date.now() + effectiveDelay + 30_000;
        const send = (targetIndex: number, targetHost: string) => {
          if (udpStopped) return;
          let socket: UdpSocket;
          try {
            socket = receiver(probe.localPort);
          } catch (error) {
            udpFailed(error);
            return;
          }
          try {
            const sent: unknown = socket.send({ address: targetHost, port: probe.port, message: exactBuffer(probe.payload) });
            if (sent && typeof (sent as PromiseLike<unknown>).then === "function") {
              void Promise.resolve(sent).then(
                () => { if (!udpStopped) markOk(targetIndex); },
                error => { handleSendError(targetIndex, error); },
              );
            } else {
              markOk(targetIndex);
            }
          } catch (error) {
            handleSendError(targetIndex, error);
          }
        };
        // One finite sweep, at most one host per tick. Other probe kinds keep their repeat interval.
        let timer: ReturnType<typeof setTimeout>;
        const run = () => {
          if (udpStopped || (probe.sweep && Date.now() > deadline)) return;
          send(baseIndex + cursor, probe.targets[cursor]);
          if (udpStopped) return;
          if (probe.sweep) {
            if (++cursor < probe.targets.length) timer = setTimeout(run, probe.interval ?? 50);
          } else if (probe.interval !== undefined) timer = setTimeout(run, probe.interval);
        };
        udpCleanup.push(() => clearTimeout(timer));
        if (effectiveDelay) timer = setTimeout(run, effectiveDelay);
        else run();
        if (udpStopped) break;
      }
      if (!tcpCandidates.length) { settled(); return; }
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
      void Promise.all(workers).then(() => {
        tcpFinished = true;
        settled();
      }, end);
    } catch (error) { failed(error); }
  }, () => cancel());
}
