import { connection } from '@kit.NetworkKit';
import { wifiManager } from '@kit.ConnectivityKit';
import { BridgeError, BridgeStatus, mapKitError } from './BridgeStatus';
import { sanitizeDeviceText } from './DeviceText';

export interface WifiLink {
  ssid: string;
  bssid?: string;
  frequency_mhz?: number;
  interface_name?: string;
  local_ip?: string;
  network_handle?: number;
}

export class NetworkLease {
  readonly previous: connection.NetHandle;
  readonly selected: connection.NetHandle;

  constructor(previous: connection.NetHandle, selected: connection.NetHandle) {
    this.previous = previous;
    this.selected = selected;
  }

  cancel(): void {}
}

export class AllblueNetBridge {
  private lease?: NetworkLease;
  private changing: boolean = false;

  supported(): boolean {
    return typeof connection?.getAllNets === 'function';
  }

  async acquire(netId: number): Promise<NetworkLease> {
    if (this.lease !== undefined || this.changing) {
      throw new BridgeError(BridgeStatus.Busy, 'A process network lease is already active');
    }
    if (netId <= 0) throw new BridgeError(BridgeStatus.InvalidArgument, 'Invalid HarmonyOS network ID');
    this.changing = true;
    try {
      const all = await connection.getAllNets();
      const selected = all.find((net: connection.NetHandle) => net.netId === netId);
      if (selected === undefined) throw new BridgeError(BridgeStatus.NotFound, 'Network is unavailable');
      const previous = await connection.getAppNet();
      await connection.setAppNet(selected);
      const lease = new NetworkLease(previous, selected);
      this.lease = lease;
      return lease;
    } catch (error) {
      throw mapKitError(error as Error);
    } finally {
      this.changing = false;
    }
  }

  async release(lease: NetworkLease): Promise<void> {
    if (this.lease !== lease) return;
    if (this.changing) throw new BridgeError(BridgeStatus.Busy, 'Process network binding is changing');
    this.changing = true;
    try {
      // The application may have deliberately changed its binding itself.
      if ((await connection.getAppNet()).netId === lease.selected.netId) {
        await connection.setAppNet(lease.previous);
      }
      this.lease = undefined;
    } catch (error) {
      throw mapKitError(error as Error);
    } finally {
      this.changing = false;
    }
  }

  async wifiInfo(includeBssid: boolean = false): Promise<WifiLink> {
    try {
      const link = await wifiManager.getLinkedInfo();
      if (link.connState !== wifiManager.ConnState.CONNECTED) {
        throw new BridgeError(BridgeStatus.NotFound, 'Wi-Fi is not associated');
      }
      const ssid = sanitizeDeviceText(link.ssid);
      if (ssid === undefined) throw new BridgeError(BridgeStatus.NotFound, 'The Wi-Fi association has no visible SSID');
      const info: WifiLink = { ssid: ssid, bssid: includeBssid ? sanitizeDeviceText(link.bssid) : undefined };
      if (link.frequency > 0) info.frequency_mhz = link.frequency;
      if (link.ipAddress !== 0) info.local_ip = this.ipv4(link.ipAddress);
      const networks = await connection.getAllNets();
      for (const net of networks) {
        try {
          const caps = await connection.getNetCapabilities(net);
          if (!caps.bearerTypes.includes(connection.NetBearType.BEARER_WIFI)) continue;
          const props = await connection.getConnectionProperties(net);
          // When multiple Wi-Fi networks exist, include only the handle that
          // owns the address reported for the current association.
          if (info.local_ip !== undefined &&
            !props.linkAddresses.some((entry: connection.LinkAddress) => entry.address.address === info.local_ip)) continue;
          info.network_handle = net.netId;
          info.interface_name = sanitizeDeviceText(props.interfaceName);
          break;
        } catch (_error) {
          // A network can disappear between enumeration and inspection.
        }
      }
      return info;
    } catch (error) {
      throw mapKitError(error as Error);
    }
  }

  hotspot(): never {
    throw new BridgeError(BridgeStatus.Unsupported, 'Hotspot control requires privileged HarmonyOS Wi-Fi APIs');
  }

  private ipv4(address: number): string {
    return [(address >>> 24) & 255, (address >>> 16) & 255, (address >>> 8) & 255, address & 255].join('.');
  }
}
