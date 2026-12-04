import { abortable, type BleAdapterState, type BleChannel, type BleMtu, type BleProfileInfo,
  type GattReadOptions, type SignalOptions, writeModes, type WriteMode } from "@allbluex/core";
import { addon, nativeCall, Op, type Handle } from "./binding.js";
import { NodeALLBlueChannel } from "./channel.js";
import { load } from "./entry.js";
import { stream } from "./stream.js";

const states: readonly BleAdapterState[] = ["unknown", "on", "off", "unauthorized", "unsupported"];
const state = (n: number): BleAdapterState => states[n] ?? "unknown";

function observe<T, R>(op: Op.BleWatchAdapter | Op.BleWatchMtu, handle: Handle | null,
  signal: AbortSignal | undefined, convert: (raw: R) => T) {
  return stream<T>(signal, async sink => {
    await load();
    if (sink.done) return () => {};
    const token = await nativeCall(() => addon().run(op, handle, null, 0));
    let timer: ReturnType<typeof setTimeout>;
    function drain() {
      if (sink.done) return;
      try {
        // The native sampler queues changes independently. Reading it never blocks the event loop.
        for (;;) {
          const value = addon().bleNext<R>(token);
          if (value === null) { sink.finish(); return; }
          if (value === undefined) break;
          sink.push(convert(value));
        }
        timer = setTimeout(drain, 50);
      } catch (error) { sink.fail(error); }
    }
    drain();
    return () => { clearTimeout(timer); addon().bleStop(token); };
  });
}
export const ble = {
  async adapterState() {
    await load();
    return state(await nativeCall(() => addon().run(Op.BleAdapter, null, null, 0)));
  },
  watchAdapterState({ signal }: SignalOptions = {}) {
    return observe(Op.BleWatchAdapter, null, signal, state);
  },
};

export class NodeBleChannel extends NodeALLBlueChannel implements BleChannel {
  readCharacteristic(characteristicUuid: string, { serviceUuid, timeoutMs = 30000, signal }: GattReadOptions = {}) {
    return abortable(signal, () => nativeCall(() => addon().run(Op.BleRead, this.handle, { characteristicUuid, serviceUuid }, timeoutMs)));
  }
  mtu() { return nativeCall(() => addon().run(Op.BleMtu, this.handle, null, 0)); }
  watchMtu({ signal }: SignalOptions = {}) {
    return observe(Op.BleWatchMtu, this.handle, signal, (value: BleMtu) => value);
  }
  async profileInfo(): Promise<BleProfileInfo> {
    const { mode, ...fields } = await nativeCall(() => addon().run(Op.BleProfile, this.handle, null, 0));
    const writeMode = (Object.keys(writeModes) as WriteMode[]).find(name => writeModes[name] === mode) ?? "default";
    return { ...fields, writeMode };
  }
}
