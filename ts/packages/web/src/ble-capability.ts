import { canonicalBleUuid, DisconnectedError, InvalidArgumentError, NotFoundError, TimeoutError, UnsupportedError,
  abortError, type BleChannel, type BleProfileInfo, type GattReadOptions } from "@allbluex/core";
import { copyBuffer, mapWebError, type WebBluetoothCharacteristic,
  type WebBluetoothGattServer } from "./web_types.js";
import type { WebALLBlueChannel } from "./web_channel.js";

export function withBleCapability(channel: WebALLBlueChannel, server: WebBluetoothGattServer,
  lifetime: AbortSignal, profile: BleProfileInfo, peer: () => number | undefined, chunkLimit?: number) {
  function connected() {
    if (channel.state !== "connected") throw new DisconnectedError("BLE device disconnected");
  }
  async function readCharacteristic(uuid: string, { serviceUuid, timeoutMs = 30000, signal }: GattReadOptions = {}) {
    connected();
    if (!Number.isSafeInteger(timeoutMs) || timeoutMs < 0 || timeoutMs > 2147483647) throw new InvalidArgumentError("Invalid GATT timeout");
    if (signal?.aborted) throw abortError(signal);
    let cancel = () => {}, disconnected = () => {}, ended = false;
    let timer: ReturnType<typeof setTimeout>;
    const interrupted = new Promise<never>((_, reject) => {
      const stop = (error: Error) => { ended = true; reject(error); };
      cancel = () => stop(abortError(signal));
      disconnected = () => stop(new DisconnectedError("BLE device disconnected"));
      timer = setTimeout(() => stop(new TimeoutError("GATT read timed out")), timeoutMs);
    });
    lifetime.addEventListener("abort", disconnected);
    signal?.addEventListener("abort", cancel);
    async function read() {
      if (!serviceUuid && !server.getPrimaryServices) throw new UnsupportedError("GATT service enumeration unavailable");
      const services = serviceUuid ? [await server.getPrimaryService(canonicalBleUuid(serviceUuid))] : await server.getPrimaryServices!();
      const matches: WebBluetoothCharacteristic[] = [];
      for (const service of services) {
        if (ended) return;
        try {
          if (service.getCharacteristics) matches.push(...(await service.getCharacteristics()).filter(c => canonicalBleUuid(c.uuid) === canonicalBleUuid(uuid)));
          else matches.push(await service.getCharacteristic(canonicalBleUuid(uuid)));
        } catch (e) { if (!(e instanceof Error && e.name === "NotFoundError")) throw e; }
      }
      if (matches.length !== 1) throw matches.length ? new InvalidArgumentError("Ambiguous GATT characteristic") : new NotFoundError("GATT characteristic not found");
      const c = matches[0];
      if (!c.readValue || c.properties?.read === false) throw new UnsupportedError("GATT characteristic is not readable");
      connected();
      if (ended) return;
      return copyBuffer(await c.readValue());
    }
    try {
      const result = await Promise.race([read(), interrupted]);
      if (!result) throw new TimeoutError("GATT read expired");
      return result;
    } catch (error) { throw mapWebError(error, "GATT read failed"); }
    finally {
      clearTimeout(timer!);
      signal?.removeEventListener("abort", cancel);
      lifetime.removeEventListener("abort", disconnected);
    }
  }
  return Object.assign(channel, {
    readCharacteristic,
    async profileInfo() { connected(); return { ...profile }; },
    async mtu() {
      connected();
      const limit = peer();
      return { ...(limit !== undefined && { peerLimit: limit }), effectivePayload: Math.min(channel.maxPacketSize, chunkLimit ?? Infinity) };
    },
    watchMtu(): never { throw new UnsupportedError("Web Bluetooth does not expose negotiated MTU changes"); },
  } satisfies Pick<BleChannel, "readCharacteristic" | "profileInfo" | "mtu" | "watchMtu">);
}
