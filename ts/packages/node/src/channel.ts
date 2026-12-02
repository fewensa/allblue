import { writeModes, DisconnectedError, type ALLBlueChannel, type ConnectionState,
  type CustomFlowConfig, type Packet, type ReadOptions, type WriteOptions, type WatchOptions, type SignalOptions } from "@allbluex/core";
import { addon, nativeCall, Op, StreamKind, type Handle } from "./binding.js";
import { abortable } from "./abort.js";
import { nativeFlow } from "./endpoint.js";
import { stream } from "./stream.js";

const states: ConnectionState[] = ["connecting", "connected", "disconnecting", "disconnected"];
export class NodeALLBlueChannel implements ALLBlueChannel {
  readonly writable: WritableStream<Uint8Array>;
  private closing?: Promise<void>;
  private readonly subscriptions = new Set<() => Promise<void>>();
  constructor(private readonly handle: Handle) {
    this.writable = new WritableStream({
      write: data => this.write(data), close: () => this.close(), abort: () => this.close(),
    });
  }
  get state() { return states[addon().inspect(this.handle, 0)]; }
  get maxPacketSize() { return addon().inspect(this.handle, 1); }
  write(data: Uint8Array, { mode = "default", signal }: WriteOptions = {}) {
    return abortable(signal, () => nativeCall(() => addon().run(Op.Write, this.handle, data, writeModes[mode])),
      () => { void this.close().catch(() => {}); });
  }
  private readBytes(op: Op.Read | Op.Exact, n: number, { timeoutMs = 30000, signal }: ReadOptions) {
    return abortable(signal, () => nativeCall(() => addon().run(op, this.handle, n, timeoutMs)),
      () => { void this.close().catch(() => {}); });
  }
  read(maxBytes = 65536, options: ReadOptions = {}) { return this.readBytes(Op.Read, maxBytes, options); }
  readExact(length: number, options: ReadOptions = {}) { return this.readBytes(Op.Exact, length, options); }
  tryRead(maxBytes = 65536) { return nativeCall(() => addon().run(Op.TryRead, this.handle, maxBytes, 0)); }
  clearReadBuffer() { return nativeCall(() => addon().run(Op.Clear, this.handle, null, 0)); }
  setCustomFlow(flow: CustomFlowConfig | null, { signal }: SignalOptions = {}) {
    return abortable(signal, () => nativeCall(() =>
      addon().run(Op.SetFlow, this.handle, flow === null ? null : nativeFlow(flow), 0)));
  }
  private observe<T, R>(kind: StreamKind, signal: AbortSignal | undefined, capacity: number | undefined,
    convert: (raw: R) => T) {
    return stream<T>(signal, sink => {
      if (this.closing) throw new DisconnectedError("Channel closed");
      const token = addon().observe<R>(kind, this.handle, capacity ?? 0, raw => sink.push(convert(raw)));
      const finish = async () => { await addon().stop(token); sink.finish(); };
      this.subscriptions.add(finish);
      return () => { this.subscriptions.delete(finish); addon().stop(token); };
    }, capacity);
  }
  watch({ signal, queueCapacity }: WatchOptions = {}) {
    if (queueCapacity !== undefined && (!Number.isSafeInteger(queueCapacity) || queueCapacity < 1))
      throw new RangeError("queueCapacity must be positive");
    return this.observe(StreamKind.Data, signal, queueCapacity, (raw: Uint8Array) => raw);
  }
  watchPackets({ signal, queueCapacity = 256 }: WatchOptions = {}) {
    if (!Number.isSafeInteger(queueCapacity) || queueCapacity < 1) throw new RangeError("queueCapacity must be positive");
    return this.observe(StreamKind.Packet, signal, queueCapacity, (raw: Packet) => raw);
  }
  watchState({ signal }: SignalOptions = {}) {
    return this.observe(StreamKind.State, signal, undefined, (raw: number) => states[raw]);
  }
  close(): Promise<void> {
    return this.closing ??= nativeCall(() => addon().run(Op.Close, this.handle, null, 0))
      .finally(() => Promise.all(Array.from(this.subscriptions, finish => finish())));
  }
  [Symbol.asyncDispose]() { return this.close(); }
}
