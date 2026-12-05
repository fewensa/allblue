import { type ConcreteTransport, type Transport } from "@allbluex/core";
import { type MiniAppApi } from "./host.js";
import { supportsLocalDiscovery } from "./net-mdns.js";

export function supportsBleDiscovery(api: MiniAppApi): boolean {
  return !!(api.openBluetoothAdapter && api.startBluetoothDevicesDiscovery &&
    api.stopBluetoothDevicesDiscovery && api.onBluetoothDeviceFound);
}

export function availableTransports(api: MiniAppApi): ReadonlySet<ConcreteTransport> {
  const available = new Set<ConcreteTransport>();
  if (api.openBluetoothAdapter && (api.createBLEConnection || api.startBluetoothDevicesDiscovery ||
      api.getBluetoothDevices || api.getConnectedBluetoothDevices)) available.add("ble");
  if (api.createTCPSocket || api.createUDPSocket || supportsLocalDiscovery(api)) available.add("net");
  return available;
}

export function unsupportedTransport(transport: Transport): string {
  return transport === "all" ? "No ALLBlue transports are supported in this MiniApp host"
    : `Transport '${transport}' is not supported in this MiniApp host`;
}
