import { unsupportedAccessories } from "@allbluex/core";
import { miniAppAccess, requireSocketAccess } from "./access.js";
import { openWithRetry, openCustomEndpoint, type OpenOptions, UnsupportedError, type ALLBlueChannel, type CustomEndpoint,
  type ALLBlueDevice as CoreDevice, type DeviceOptions as CoreOptions, supportsTransport as containsTransport, type Transport, type ConcreteTransport } from "@allbluex/core";
import { discoveryState } from "./discovery-state.js";
import { bleState } from "./ble-state.js";
import { type MiniAppBleChannel, type MiniAppBleEndpoint } from "./channel.js";
import { devices, discover } from "./discovery.js";
import { host, type MiniAppConfig } from "./host.js";
import { HotspotOpen } from "./hotspot-lease.js";
import { openBle } from "./ble-open.js";
import { retryableConnect } from "./connect-errors.js";
import { MiniAppTcpDriver, MiniAppUdpDriver } from "./net-sockets.js";
import { interfaces } from "./interfaces.js";
import { discoverNet } from "./net-discovery.js";
import { readable } from "./streams.js";
import type { ALLBlueDevice, DeviceOptions, Endpoint, NetDevice, NetDeviceOptions, TcpEndpoint, UdpEndpoint } from "./net-types.js";

import { availableTransports, supportsBleDiscovery, unsupportedTransport } from "./capabilities.js";

function namespace(config: () => MiniAppConfig) {
  function supportedTransports(): ReadonlySet<ConcreteTransport> {
    try { return availableTransports(host(config())); }
    catch (error) {
      if (error instanceof UnsupportedError) return new Set();
      throw error;
    }
  }

  function supportsTransport(transport: Transport): boolean {
    return containsTransport(transport, supportedTransports());
  }

  function open(ep: MiniAppBleEndpoint, options?: OpenOptions): Promise<MiniAppBleChannel>;
  function open(ep: TcpEndpoint, options?: OpenOptions): Promise<MiniAppTcpDriver>;
  function open(ep: UdpEndpoint, options?: OpenOptions): Promise<MiniAppUdpDriver>;
  function open(ep: TcpEndpoint | UdpEndpoint, options?: OpenOptions): Promise<MiniAppTcpDriver | MiniAppUdpDriver>;
  function open(ep: Endpoint, options?: OpenOptions): Promise<ALLBlueChannel>;
  function open(ep: CustomEndpoint, options?: OpenOptions): Promise<ALLBlueChannel>;
  async function open(ep: Endpoint | CustomEndpoint, options?: OpenOptions) {
    if (ep.transport === "custom") return openCustomEndpoint(ep, options);
    if (!supportsTransport(ep.transport)) throw new UnsupportedError(unsupportedTransport(ep.transport));
    const settings = config();
    if (ep.transport !== "net") return openBle(settings, ep, options);
    const api = host(settings);
    const hotspotOpen = ep.wifi && options?.retry ? new HotspotOpen() : undefined;
    function connect(target: TcpEndpoint | UdpEndpoint, signal?: AbortSignal, budget?: number) {
      const scope = { ...(signal && { signal }), ...(options?.interactive && { interactive: true }), ...(hotspotOpen && { hotspotOpen }) };
      if (target.protocol === "tcp") {
        return MiniAppTcpDriver.open(api, { ...target, connectTimeoutMs: Math.min(target.connectTimeoutMs ?? (target.wifi ? 30000 : 5000), budget ?? Infinity) },
          { ...scope, ...(settings.platform && { platform: settings.platform }) });
      }
      if (target.protocol === "udp") return MiniAppUdpDriver.open(api, target, scope);
      throw new UnsupportedError("Unknown net socket protocol");
    }
    if (!options?.retry) {
      requireSocketAccess(api, ep);
      return connect(ep, options?.signal);
    }
    const clock = api.getPerformance?.();
    return openWithRetry<TcpEndpoint | UdpEndpoint, MiniAppTcpDriver | MiniAppUdpDriver>(options, async () => {
      requireSocketAccess(api, ep);
      return ep;
    }, connect, retryableConnect, clock?.now.bind(clock)).finally(() => hotspotOpen?.close());
  }
  function find(options: NetDeviceOptions): ReadableStream<NetDevice>;
  function find(options?: CoreOptions): ReadableStream<CoreDevice>;
  function find(options?: DeviceOptions): ReadableStream<ALLBlueDevice>;
  function find(options?: DeviceOptions) {
    const transport = options?.transport ?? "all";
    const available = supportedTransports();
    if (!containsTransport(transport, available)) {
      return readable<ALLBlueDevice>(sink => sink.error(new UnsupportedError(unsupportedTransport(transport))), () => {});
    }
    const settings = config();
    const api = host(settings);
    if (options?.transport === "net") return discoverNet(api, { ...options, transport: "net" });
    if (transport === "all" && !supportsBleDiscovery(api)) {
      return readable<ALLBlueDevice>(sink => sink.close(), () => {});
    }
    return discover(api, settings, options);
  }
  return {
    supportedTransports,
    supportsTransport,
    classic: unsupportedAccessories("MiniApp Bluetooth"),
    net: { interfaces: () => interfaces(host(config())) },
    ble: bleState(config),
    ...discoveryState(config),
    ...miniAppAccess(config),
    open: open,
    devices: async (options?: CoreOptions) => {
      const kind = options?.transport ?? "all";
      const available = supportedTransports();
      if (!containsTransport(kind, available)) throw new UnsupportedError(unsupportedTransport(kind));
      if (!available.has("ble") || kind === "net") return [];
      return devices(host(config()), options);
    },
    discover: find,
  };
}
export type MiniAppNamespace = ReturnType<typeof namespace>;
export function createMiniAppALLBlue(config: MiniAppConfig = {}): MiniAppNamespace {
  return namespace(() => config);
}
let current: MiniAppConfig = {};
export function configureMiniApp(config: MiniAppConfig): void { current = config; }
export const ALLBlue = namespace(() => current);

export const { supportedTransports, supportsTransport } = ALLBlue;
