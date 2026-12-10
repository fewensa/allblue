import type { Endpoint } from "./endpoints.js";

/** Device display text ends at the first NUL, as it does in the native SDKs. */
export function deviceText(value: string | null | undefined): string | undefined {
  return value?.split("\0", 1)[0] || undefined;
}

export const transports = { all: 0, ble: 1, classic: 2, usb: 3, serial: 4, net: 5 } as const;
export type Transport = keyof typeof transports;
export type ConcreteTransport = Exclude<Transport, "all">;

/** Decode a transport mask. Runtime packages query the mask or host capabilities. */
export function supportedTransports(mask = 0): ReadonlySet<ConcreteTransport> {
  const available = new Set<ConcreteTransport>();
  for (const kind of Object.keys(transports) as Transport[]) {
    if (kind !== "all" && (mask & (1 << transports[kind]))) available.add(kind);
  }
  return available;
}

export function supportsTransport(
  transport: Transport, available: ReadonlySet<ConcreteTransport> = supportedTransports(),
): boolean {
  return transport === "all" ? available.size > 0 : available.has(transport);
}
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
