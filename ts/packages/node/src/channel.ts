import { throwIfAborted, writeModes, DisconnectedError, TimeoutError, type ALLBlueChannel, type ConnectionState,
  type CustomFlowConfig, type DisconnectReason, type Packet, type ReadOptions, type WriteOptions,
  type WriteReport, type WriteReportOptions, type WatchOptions, type SignalOptions, abortable } from "@allbluex/core";
import { addon, nativeCall, Op, StreamKind, translate, type Handle } from "./binding.js";
import { nativeFlow } from "./endpoint.js";
import { stream } from "./stream.js";

const states: ConnectionState[] = ["connecting", "connected", "disconnecting", "disconnected"];
const disconnectKinds = [undefined, "localClose", "deviceRemoved", "bluetoothLinkLost",
  "networkLost", "peerClosed", "transportError", "unknown"] as const;
const writeOutcomes = ["success", "failure", "cancelled"] as const;
const writeConfirmations = ["driverAccepted", "osAccepted", "peerAcknowledged"] as const;

export class NodeALLBlueChannel implements ALLBlueChannel {
  readonly writable: WritableStream<Uint8Array>;
  private closing?: Promise<void>;
  private readonly subscriptions = new Set<() => Promise<void>>();
  constructor(protected readonly handle: Handle) {
    this.writable = new WritableStream({
      write: data => this.write(data), close: () => this.close(), abort: () => this.close(),
    });
  }
  netInfo() { return nativeCall(async () => addon().netInfo(this.handle)); }
  get state() { return states[addon().inspect(this.handle, 0)]; }
  get disconnectReason(): DisconnectReason | undefined {
    const raw = addon().disconnectReason(this.handle);
    if (!raw) return undefined;
    return { ...raw, kind: disconnectKinds[raw.kind] ?? "unknown" };
  }
  get maxPacketSize() { return addon().inspect(this.handle, 1); }
  write(data: Uint8Array, { mode = "default", signal, withResponse, characteristicUuid }: WriteOptions = {}) {
    return abortable(signal, () => nativeCall(() => addon().run(Op.Write, this.handle,
      withResponse === undefined && characteristicUuid === undefined ? data :
        { data, characteristicUuid, response: withResponse === undefined ? -1 : +withResponse }, writeModes[mode])),
      () => { void this.close().catch(() => {}); });
  }
  async writeReport(data: Uint8Array, { mode = "default", withResponse, characteristicUuid,
    onSubmitted }: WriteReportOptions = {}): Promise<WriteReport> {
    let callbackFailure: { error: unknown } | undefined;
    const raw = await nativeCall(() => addon().run(Op.WriteReport, this.handle, {
      data, characteristicUuid,
      response: withResponse === undefined ? undefined : +withResponse,
      onSubmitted: onSubmitted && (() => {
        try { onSubmitted(); } catch (error) { callbackFailure = { error }; }
      }),
    }, writeModes[mode]));
    if (callbackFailure) throw callbackFailure.error;
    const { error, ...counts } = raw;
    return {
      ...counts,
      outcome: writeOutcomes[raw.outcome] ?? "failure",
      confirmation: writeConfirmations[raw.confirmation] ?? "driverAccepted",
      ...(error ? { error: translate(error) as Error } : {}),
    };
  }
  cancelWrites(): void {
    try { addon().cancelWrites(this.handle); } catch (error) { throw translate(error); }
  }
  private readBytes(op: Op.Read | Op.Exact, n: number, { timeoutMs = 30000, signal }: ReadOptions) {
    if (!signal || !Number.isSafeInteger(timeoutMs) || timeoutMs < 0 || timeoutMs > 0xffffffff) {
      throwIfAborted(signal);
      return nativeCall(() => addon().run(op, this.handle, n, timeoutMs));
    }
    return this.readCancellable(op, n, timeoutMs, signal);
  }
  private async readCancellable(op: Op.Read | Op.Exact, n: number, timeoutMs: number, signal: AbortSignal) {
    throwIfAborted(signal);
    const deadline = performance.now() + timeoutMs;
    const chunks: Uint8Array[] = [];
    let received = 0;
    do {
      // Only a bounded native read is outstanding. When cancellation returns,
      // no abandoned read can steal the caller's next packet.
      const remaining = Math.max(0, Math.ceil(deadline - performance.now()));
      let chunk: Uint8Array;
      try {
        chunk = await nativeCall(() => addon().run(Op.Read, this.handle, n - received, Math.min(20, remaining)));
      } catch (error) {
        throwIfAborted(signal);
        if (error instanceof TimeoutError && performance.now() < deadline) continue;
        throw error;
      }
      throwIfAborted(signal);
      if (op === Op.Read || chunk.length === n) return chunk;
      chunks.push(chunk);
      received += chunk.length;
    } while (received < n);
    const result = new Uint8Array(received);
    let offset = 0;
    for (const chunk of chunks) { result.set(chunk, offset); offset += chunk.length; }
    return result;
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
      let terminalSeen = false;
      const token = addon().observe<R>(kind, this.handle, capacity ?? 0, raw => {
        if (kind === StreamKind.State && raw === 3) {
          if (terminalSeen) return;
          terminalSeen = true;
          sink.push(convert(raw));
          void finish();
        } else sink.push(convert(raw));
      });
      let stateToken: Handle | undefined;
      let finishing: Promise<void> | undefined;
      const drain = () => Promise.all([addon().stop(token), stateToken && addon().stop(stateToken)]);
      const finish = () => finishing ??= (async () => {
        let cause: unknown;
        if (kind !== StreamKind.State) {
          try { addon().inspect(this.handle, 2); } catch (error) { cause = error; }
        }
        await drain();
        if (cause) sink.fail(cause); else sink.finish();
      })();
      if (kind !== StreamKind.State) {
        try {
          stateToken = addon().observe<number>(StreamKind.State, this.handle, 0, state => {
            if (state === 3) void finish();
          });
          if (this.state === "disconnected") void finish();
        } catch (error) { void drain(); throw error; }
      }
      this.subscriptions.add(finish);
      return () => { this.subscriptions.delete(finish); void drain(); };
    }, capacity);
  }
  watch({ signal, queueCapacity = 256 }: WatchOptions = {}) {
    if (!Number.isSafeInteger(queueCapacity) || queueCapacity < 1)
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
