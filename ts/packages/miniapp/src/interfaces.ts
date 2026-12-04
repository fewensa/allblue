import { InvalidArgumentError, UnsupportedError } from "@allbluex/core";
import { invoke, netError } from "./host-call.js";
import type { MiniAppNetApi } from "./net-host.js";
import { ipv4Number } from "./probe-targets.js";

export interface NetInterface {
  readonly localIp: string;
  readonly prefixLen?: number;
}

export async function interfaces(api: MiniAppNetApi): Promise<NetInterface[]> {
  const method = api.getLocalIPAddress;
  if (!method) throw new UnsupportedError("The host does not expose getLocalIPAddress");
  const result = await invoke<{ localip: string; netmask?: string; errMsg?: string }>(
    (success, fail) => method.call(api, { success, fail }), netError);
  if (!result.localip) throw new UnsupportedError("The host did not report a local IPv4 address");
  ipv4Number(result.localip);
  if (!result.netmask) return [{ localIp: result.localip }];
  const bits = ipv4Number(result.netmask).toString(2).padStart(32, "0");
  if (!/^1*0*$/.test(bits)) throw new InvalidArgumentError("The host returned a noncontiguous subnet mask");
  return [{ localIp: result.localip, prefixLen: bits.replace(/0+$/, "").length }];
}
