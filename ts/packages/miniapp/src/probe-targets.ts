import { InvalidArgumentError, UnsupportedError } from "@allbluex/core";
import type { UdpProbeTarget } from "./net-types.js";

export function milliseconds(value: number, min = 0) {
  if (!Number.isSafeInteger(value) || value < min || value > 2147483647) {
    throw new InvalidArgumentError("Invalid probe timer duration");
  }
  return value;
}

function ipv4(value: number) {
  return [24, 16, 8, 0].map(shift => (value >>> shift) & 255).join(".");
}

export function ipv4Number(ip: string) {
  const parts = ip.split(".");
  if (parts.length !== 4 || !parts.every(n => /^(0|[1-9]\d{0,2})$/.test(n) && Number(n) <= 255)) {
    throw new InvalidArgumentError("Invalid IPv4 address");
  }
  return parts.reduce((value, octet) => value * 256 + Number(octet), 0);
}

function subnet(cidr: string) {
  const match = /^(\d{1,3}(?:\.\d{1,3}){3})\/(\d{1,2})$/.exec(cidr);
  if (!match) throw new InvalidArgumentError("Expected IPv4 CIDR");
  const prefix = Number(match[2]);
  if (prefix > 32) throw new InvalidArgumentError("Invalid IPv4 prefix");
  const value = ipv4Number(match[1]);
  const count = 2 ** (32 - prefix);
  const network = Math.floor(value / count) * count;
  return { network, count };
}

export function probeTargets(target: UdpProbeTarget): string[] {
  if (typeof target === "string") return [target];
  if ("host" in target) return [target.host];
  if (target.kind === "globalBroadcast") return ["255.255.255.255"];
  if (!("cidr" in target)) throw new UnsupportedError("A subnet broadcast requires an explicit IPv4 CIDR");
  const { network, count } = subnet(target.cidr);
  if (target.kind === "directedBroadcast") {
    if (count < 4) throw new InvalidArgumentError("The CIDR has no directed broadcast address");
    return [ipv4(network + count - 1)];
  }
  const { maxHosts } = target;
  if (!Number.isInteger(maxHosts) || maxHosts < 1 || maxHosts > 254) {
    throw new InvalidArgumentError("A host sweep requires a limit between 1 and 254");
  }
  const first = count <= 2 ? network : network + 1;
  const usable = count <= 2 ? count : count - 2;
  return Array.from({ length: Math.min(maxHosts, usable) }, (_, i) => ipv4(first + i));
}
