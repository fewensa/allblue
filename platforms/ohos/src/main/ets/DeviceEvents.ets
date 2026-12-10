import type { DisconnectKind } from './BridgeStatus';

export interface DeviceEvents {
  onData: (data: Uint8Array, service?: string, characteristic?: string) => void;
  onDisconnect: (kind: DisconnectKind, status: number, message: string) => void;
  onMtu?: (mtu: number) => void;
}

export interface DiscoveredDevice {
  id: string;
  name?: string;
  rssi?: number;
  advertisement?: Uint8Array;
  bonded?: boolean;
}

export type DeviceFound = (device: DiscoveredDevice) => void;
