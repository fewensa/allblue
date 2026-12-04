import type { Endpoint } from "./endpoints.js";

export const transports = { all: 0, ble: 1, classic: 2, usb: 3, serial: 4, net: 5 } as const;
export type Transport = keyof typeof transports;
export type BleAdapterState = "on" | "off" | "unauthorized" | "unsupported" | "unknown";
export type DeviceDetail =
  | import("./net.js").NetDetail
  | { readonly kind: "ble"; readonly rssi: number; readonly connectable: boolean;
      readonly serviceUuids: readonly string[];
      readonly localName?: string; readonly address?: string; readonly txPowerDbm?: number;
      readonly serviceData?: Readonly<Record<string, Uint8Array>>;
      readonly manufacturerData: ReadonlyArray<{ companyId: number; data: Uint8Array }> }
  | { readonly kind: "classic"; readonly paired: boolean; readonly rssi?: number;
      readonly sppUuids: readonly string[]; readonly mfiProtocols: readonly string[] }
  | { readonly kind: "usb"; readonly vid: number; readonly pid: number;
      readonly serialNumber?: string; readonly interfaceNumber?: number }
  | { readonly kind: "serial"; readonly path: string; readonly vid?: number;
      readonly pid?: number; readonly serialNumber?: string };
export interface ALLBlueDevice {
  readonly id: string;
  readonly name: string | null;
  readonly transport: Exclude<Transport, "all">;
  readonly detail: DeviceDetail;
  toEndpoint(): Endpoint;
}
