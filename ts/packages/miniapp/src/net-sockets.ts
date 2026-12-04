import { InvalidArgumentError, IoError, UnsupportedError, type NetInfo, type AccessOptions } from "@allbluex/core";
import { DeviceUnavailableError, netError, SocketRefusedError, SocketTimedOutError } from "./host-call.js";
import { connectFailure } from "./connect-errors.js";
import { address } from "./net-channel.js";
import { HotspotSocket, validateWifi } from "./hotspot-socket.js";
import type { HotspotOpen } from "./hotspot-lease.js";
import { MiniAppWifiHotspot } from "./hotspot.js";
import type { MiniAppConfig } from "./host.js";
import type { MiniAppNetApi, MiniAppWifiApi, TcpSocket, UdpSocket, SocketMessage } from "./net-host.js";
import type { TcpEndpoint, UdpEndpoint } from "./net-types.js";
import { size } from "./ring.js";
import { bounded, check } from "./wait.js";

export function bindUdp(socket: UdpSocket, port?: number, broadcast = false) {
  if (port !== undefined && (!Number.isInteger(port) || port < 0 || port > 65535)) {
    throw new InvalidArgumentError("Invalid local UDP port");
  }
  if (socket.bind(port) < 0) throw new IoError("UDP bind failed");
  if (broadcast) socket.setBroadcast?.(true);
}
export function udpSocket(api: MiniAppNetApi) {
  if (!api.createUDPSocket) throw new UnsupportedError("Host does not implement createUDPSocket");
  try { return api.createUDPSocket(); } catch (error) { throw netError(error); }
}

export class MiniAppTcpDriver extends HotspotSocket {
  private observed: NetInfo = {};
  async netInfo(): Promise<NetInfo> { return { ...this.observed }; }
  protected override observeMessage({ localInfo, remoteInfo }: SocketMessage) {
    if (localInfo || remoteInfo) {
      this.observed = {
        ...this.observed,
        ...(localInfo && { localIp: localInfo.address, localPort: localInfo.port }),
        ...(remoteInfo && { remoteIp: remoteInfo.address, remotePort: remoteInfo.port }),
      };
    }
  }
  private constructor(private tcp: TcpSocket, ep: TcpEndpoint) {
    super(tcp, ep.ringCapacity, 65536, false, ep.customFlow);
  }
  static async open(api: MiniAppNetApi & MiniAppWifiApi, ep: TcpEndpoint,
    options: AccessOptions & { hotspotOpen?: HotspotOpen } & Pick<MiniAppConfig, "platform"> = {}) {
    let { signal } = options;
    const { platform } = options;
    validateWifi(ep.wifi, ep.bind, ep.bindWifi);
    address(ep.host, ep.port);
    const deadline = Date.now() + size(ep.connectTimeoutMs ?? (ep.wifi ? 30000 : 5000));
    check(signal, deadline);
    if (!api.createTCPSocket) throw new UnsupportedError("Host does not implement createTCPSocket");
    let socket: TcpSocket;
    try { socket = api.createTCPSocket(); } catch (error) { throw netError(error); }
    let channel: MiniAppTcpDriver | undefined;
    let attached: Awaited<ReturnType<MiniAppTcpDriver["associate"]>> | undefined;
    let connecting = false;
    try {
      channel = new MiniAppTcpDriver(socket, ep);
      channel.listen();
      const bindWifi = ep.wifi ? true : ep.bindWifi ?? ep.bind?.bindWifi;
      if (ep.wifi) {
        const system = platform ?? api.getDeviceInfo?.().platform ?? api.getSystemInfoSync?.().platform;
        const bssidBinding = !!socket.bindWifi && !!socket.onBindWifi && !!socket.offBindWifi && system?.toLowerCase() !== "ios";
        if (!bssidBinding && !api.canIUse?.("TCPSocket.connect.object.bindWifi")) {
          throw new UnsupportedError("Host does not confirm TCP Wi-Fi binding support");
        }
        attached = await channel.associate(api, ep.wifi, options, deadline);
        signal = attached.signal;
        if (bssidBinding) await channel.bindSelected(socket, attached.session.info.bssid, deadline, signal);
      } else if (bindWifi && socket.bindWifi) {
        const system = platform ?? api.getDeviceInfo?.().platform ?? api.getSystemInfoSync?.().platform;
        if (system?.toLowerCase() !== "ios") await channel.bind(api, ep, deadline, signal);
      }
      connecting = true;
      await channel.handshake(
        ready => socket.onConnect(ready), ready => socket.offConnect?.(ready),
        () => socket.connect({ address: ep.host, port: ep.port, ...(bindWifi !== undefined && { bindWifi }) }),
        deadline, signal,
      );
      connecting = false;
      if (attached) await channel.whileOpen(attached.session.verify);
      channel.connected();
      return channel;
    } catch (error) {
      if (channel) await channel.close().catch(() => {});
      else socket.close();
      if (options.signal?.aborted || ep.wifi?.signal?.aborted) throw error;
      const failure = netError(error);
      if (connecting && (failure instanceof SocketRefusedError || failure instanceof SocketTimedOutError)) {
        throw connectFailure(failure);
      }
      throw failure;
    } finally { attached?.dispose(); }
  }
  private async bind(api: MiniAppWifiApi, ep: TcpEndpoint, deadline: number, signal?: AbortSignal) {
    const socket = this.tcp;
    if (!socket.onBindWifi) throw new UnsupportedError("Wi-Fi binding events are unavailable");
    let bssid = ep.bind?.bssid;
    if (!bssid) {
      const hotspot = new MiniAppWifiHotspot({ api });
      const network = await this.whileOpen(() => hotspot.currentNetwork({
        ...(signal && { signal }), timeoutMs: Math.max(0, deadline - Date.now()),
      }));
      bssid = network?.bssid;
    }
    if (!bssid) throw new DeviceUnavailableError("The host did not report a connected BSSID");
    await this.handshake(
      ready => socket.onBindWifi!(ready), ready => socket.offBindWifi?.(ready),
      () => socket.bindWifi!({ BSSID: bssid }), deadline, signal,
    );
  }
  private async handshake(subscribe: (ready: () => void) => void, detach: (ready: () => void) => void,
    start: () => void | PromiseLike<void>, deadline: number, signal?: AbortSignal) {
    let ready: (() => void) | undefined;
    try {
      await bounded(() => this.whileOpen(() => new Promise<void>((resolve, reject) => {
        subscribe(ready = resolve);
        start()?.then(resolve, reject);
      })), signal, deadline);
    } finally { if (ready) detach(ready); }
  }
  protected transmit(buffer: ArrayBuffer) { return this.tcp.write(buffer); }
}
export class MiniAppUdpDriver extends HotspotSocket {
  private constructor(private udp: UdpSocket, private ep: UdpEndpoint, limit: number) {
    super(udp, ep.ringCapacity, limit, true, ep.customFlow);
  }
  static async open(api: MiniAppNetApi & MiniAppWifiApi, ep: UdpEndpoint, options: AccessOptions & { hotspotOpen?: HotspotOpen } = {}) {
    validateWifi(ep.wifi, ep.bind);
    check(options.signal);
    address(ep.remoteHost, ep.remotePort);
    const limit = size(ep.maxDatagramSize ?? 1472, 1);
    if (limit > 65507) throw new InvalidArgumentError("UDP datagram size exceeds 65507 bytes");
    const socket = udpSocket(api);
    let channel: MiniAppUdpDriver | undefined;
    let attached: Awaited<ReturnType<MiniAppUdpDriver["associate"]>> | undefined;
    try {
      channel = new MiniAppUdpDriver(socket, ep, limit);
      channel.listen();
      if (ep.wifi) {
        if (!socket.bindWifi || !socket.onBindWifi || !socket.offBindWifi) throw new UnsupportedError("Host UDP socket only binds a local port");
        const deadline = Date.now() + size(ep.wifi.timeoutMs ?? 30000);
        attached = await channel.associate(api, ep.wifi, options, deadline);
        await channel.bindSelected(socket, attached.session.info.bssid, deadline, attached.signal);
      }
      bindUdp(socket, ep.localPort, ep.broadcast);
      if (attached) await channel.whileOpen(attached.session.verify);
      channel.connected();
      return channel;
    } catch (error) {
      if (channel) await channel.close().catch(() => {});
      else socket.close();
      throw netError(error);
    } finally { attached?.dispose(); }
  }
  protected transmit(buffer: ArrayBuffer) {
    return this.udp.send({ address: this.ep.remoteHost, port: this.ep.remotePort, message: buffer });
  }
}
