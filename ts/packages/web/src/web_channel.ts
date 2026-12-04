import { throwIfAborted, abortError, abortable, SerialWrites, WriteProgress } from "@allbluex/core";
import {
  DisconnectedError,
  InvalidArgumentError,
  IoError,
  TimeoutError,
  errorFromStatus,
  writeModes,
  type ALLBlueChannel,
  type Packet,
  type ConnectionState,
  type CustomFlowConfig,
  type DisconnectReason,
  type ReadOptions,
  type SignalOptions,
  type WatchOptions,
  type WriteMode,
  type WriteOptions,
  type WriteReport,
  type WriteReportOptions,
  type WriteConfirmation,
  UnsupportedError,
} from "@allbluex/core";
import { PacketStreams } from "./packet_streams.js";
import { WasmChannelEngine, loadWasmRuntime, type WasmRuntime } from "./wasm_engine.js";

export interface WebTransportCallbacks {
  onData(bytes: Uint8Array, source?: Omit<Packet, "data">): void;
  onFlowControl(bytes: Uint8Array): void;
  onWriteReady(ready: boolean): void;
  onMaxPacketSize(size: number): void;
  onDisconnected(reason?: DisconnectReason): void;
  onReadError(error: Error): void;
}

export interface WebTransportAdapter {
  readonly writeTiming?: { interChunkDelayMs?: number; writeStallTimeoutMs?: number; ivtFallbackOnCreditTimeout?: boolean };
  readonly initialMaxPacketSize: number;
  readonly defaultWriteMode: WriteMode;
  readonly overrideChunkSize?: number | undefined;
  start(callbacks: WebTransportCallbacks): Promise<void>;
  readonly pullMode?: boolean;
  requestRead?(length: number, onEmpty?: () => void): void;
  readonly writeConfirmation?: WriteConfirmation;
  prepareWrite?(options: WriteOptions, signal: AbortSignal): Promise<WebPacketWriter>;
  sendPacket(slice: Uint8Array, lifetime?: AbortSignal, beforeSubmit?: AbortSignal): Promise<number | void>;
  close(): Promise<void>;
}

export interface WebPacketWriter {
  confirmation: WriteConfirmation;
  sendPacket(slice: Uint8Array, lifetime?: AbortSignal, beforeSubmit?: AbortSignal): Promise<number | void>;
}

export class PartialPacketWriteError extends IoError {
  constructor(message: string, readonly confirmedBytes: number) { super(message); }
}

interface WatcherRegistration {
  readonly id: number;
  pump(): void;
  closeOnDisconnect(): void;
}

export class WebALLBlueChannel implements ALLBlueChannel {
  readonly writable: WritableStream<Uint8Array>;

  private readonly engine: WasmChannelEngine;
  private readonly packets = new PacketStreams();
  private readonly watchers = new Set<WatcherRegistration>();
  private readonly stateListeners = new Set<(state: ConnectionState) => void>();
  private readonly readWaiters = new Set<() => void>();
  private readonly writeWaiters = new Set<() => void>();

  private readError: Error | undefined;
  private currentState: ConnectionState = "connected";
  private terminal: DisconnectReason | undefined;
  private currentMaxPacketSize: number;
  private customFlow: CustomFlowConfig | undefined;
  private readonly writes = new SerialWrites();
  private readonly lifetime = new AbortController();
  private closing: Promise<void> | undefined;

  private constructor(
    private readonly adapter: WebTransportAdapter,
    engine: WasmChannelEngine,
    initialMaxPacketSize: number,
  ) {
    this.engine = engine;
    this.currentMaxPacketSize = Math.max(1, initialMaxPacketSize);
    this.engine.setMaxPacketSize(this.currentMaxPacketSize);
    if (adapter.overrideChunkSize !== undefined && adapter.overrideChunkSize > 0) {
      this.engine.setOverrideChunkSize(adapter.overrideChunkSize);
    }
    this.writable = new WritableStream<Uint8Array>({
      write: data => this.write(data),
      close: () => this.close(),
      abort: () => this.close(),
    });
  }

  static async create(
    adapter: WebTransportAdapter,
    options: {
      ringCapacity?: number;
      writeMode?: WriteMode;
      overrideChunkSize?: number;
      customFlow?: CustomFlowConfig;
      runtime?: WasmRuntime;
    } = {},
  ): Promise<WebALLBlueChannel> {
    const runtime = options.runtime ?? (await loadWasmRuntime());
    const mode = options.writeMode ?? adapter.defaultWriteMode;
    const engine = runtime.createEngine(options.ringCapacity ?? 0, mode);
    const channel = new WebALLBlueChannel(adapter, engine, adapter.initialMaxPacketSize);
    if (options.overrideChunkSize !== undefined && options.overrideChunkSize > 0) {
      engine.setOverrideChunkSize(options.overrideChunkSize);
    }
    if (options.customFlow) {
      await channel.setCustomFlow(options.customFlow);
    }
    try {
      await adapter.start({
        onData: (bytes, source) => channel.handleInboundData(bytes, source),
        onFlowControl: bytes => channel.handleFlowControl(bytes),
        onWriteReady: ready => channel.handleWriteReady(ready),
        onMaxPacketSize: size => channel.handleMaxPacketSize(size),
        onReadError: error => {
          channel.readError = error;
          channel.notifyReadWaiters();
        },
        onDisconnected: reason => channel.handleDisconnected(reason),
      });
      return channel;
    } catch (error) {
      engine.setDisconnected();
      engine.free();
      throw error;
    }
  }

  get state(): ConnectionState {
    if (this.currentState === "disconnecting" || this.currentState === "disconnected") {
      return this.currentState;
    }
    return this.engine.state();
  }

  get maxPacketSize(): number {
    return this.currentMaxPacketSize;
  }

  get disconnectReason(): DisconnectReason | undefined {
    return this.currentState === "disconnected" ? this.terminal : undefined;
  }

  private handleInboundData(bytes: Uint8Array, source?: Omit<Packet, "data">): void {
    if (this.engine.isFreed) return;
    this.packets.push(bytes, source);
    if (bytes.byteLength === 0) {
      this.notifyReadWaiters();
      return;
    }
    this.engine.pushInboundData(bytes);
    for (const watcher of this.watchers) {
      watcher.pump();
    }
    this.notifyReadWaiters();
  }

  private handleFlowControl(packet: Uint8Array): void {
    if (this.engine.isFreed || packet.byteLength === 0) {
      return;
    }
    if (packet.byteLength >= 3 && packet[0] === 0x02) {
      const announcedMtu = packet[1] | (packet[2] << 8);
      if (announcedMtu > 0) {
        this.currentMaxPacketSize = announcedMtu;
        this.engine.setMaxPacketSize(announcedMtu);
      }
    }
    this.engine.pushFlowControl(packet);
    if (this.customFlow) {
      const decision = this.customFlow.parsePacket(packet);
      const creditDelta = decision.creditDelta ?? 0;
      const newMtu = decision.newMtu ?? 0;
      if (newMtu > 0) {
        this.currentMaxPacketSize = newMtu;
        this.engine.setMaxPacketSize(newMtu);
      }
      this.engine.applyCustomFlowDelta(creditDelta, newMtu);
    }
    this.notifyWriteWaiters();
  }

  private handleWriteReady(ready: boolean): void {
    if (this.engine.isFreed) {
      return;
    }
    this.engine.setWriteReady(ready);
    if (ready) {
      this.notifyWriteWaiters();
    }
  }

  private handleMaxPacketSize(size: number): void {
    if (this.engine.isFreed || size <= 0) {
      return;
    }
    this.currentMaxPacketSize = size;
    this.engine.setMaxPacketSize(size);
    this.notifyWriteWaiters();
  }

  private handleDisconnected(reason: DisconnectReason = { kind: "unknown" }): void {
    if (this.currentState === "disconnected") {
      return;
    }
    this.terminal ??= Object.freeze({ ...reason });
    this.currentState = "disconnected";
    const error = new DisconnectedError("Channel disconnected");
    this.writes.cancel(error);
    this.lifetime.abort(new DisconnectedError(error.message));
    this.engine.setDisconnected();
    this.packets.close();
    for (const watcher of this.watchers) {
      watcher.pump();
      watcher.closeOnDisconnect();
    }
    this.emitState("disconnected");
    this.notifyReadWaiters();
    this.notifyWriteWaiters();
  }

  private emitState(state: ConnectionState): void {
    for (const listener of this.stateListeners) {
      listener(state);
    }
  }

  private notifyReadWaiters(): void {
    const waiters = Array.from(this.readWaiters);
    this.readWaiters.clear();
    for (const wake of waiters) {
      wake();
    }
  }

  private notifyWriteWaiters(): void {
    const waiters = Array.from(this.writeWaiters);
    this.writeWaiters.clear();
    for (const wake of waiters) {
      wake();
    }
  }

  private waitForEvent(
    bucket: Set<() => void>,
    signal?: AbortSignal,
    timeoutMs?: number,
  ): Promise<"event" | "timeout"> {
    if (signal?.aborted) {
      return Promise.reject(abortError(signal));
    }
    return new Promise<"event" | "timeout">((resolve, reject) => {
      let timer: ReturnType<typeof setTimeout> | undefined;
      const cleanup = () => {
        bucket.delete(onEvent);
        if (timer !== undefined) {
          clearTimeout(timer);
        }
        signal?.removeEventListener("abort", onAbort);
      };
      const onEvent = () => {
        cleanup();
        resolve("event");
      };
      const onAbort = () => {
        cleanup();
        reject(abortError(signal));
      };
      bucket.add(onEvent);
      signal?.addEventListener("abort", onAbort, { once: true });
      if (timeoutMs !== undefined) {
        timer = setTimeout(() => {
          cleanup();
          resolve("timeout");
        }, Math.max(0, timeoutMs));
      }
    });
  }

  write(data: Uint8Array, options: WriteOptions = {}): Promise<void> {
    return abortable(options.signal, () => this.queueWrite(data, options));
  }

  writeReport(data: Uint8Array, options: WriteReportOptions = {}): Promise<WriteReport> {
    if (!(data instanceof Uint8Array)) return Promise.reject(new InvalidArgumentError("Expected bytes to write"));
    const payload = new Uint8Array(data);
    const progress = new WriteProgress(payload.byteLength, this.adapter.writeConfirmation ?? "driverAccepted",
      false, options.onSubmitted);
    return this.queueWrite(payload, options, progress).then(() => progress.result(), error => progress.failure(error));
  }

  cancelWrites(): void { this.writes.cancel(); }

  private queueWrite(data: Uint8Array, options: WriteOptions, progress?: WriteProgress): Promise<void> {
    if (!(data instanceof Uint8Array)) {
      return Promise.reject(new InvalidArgumentError("write data must be a Uint8Array"));
    }
    return this.writes.run(options.signal, async signal => {
      if (this.currentState !== "connected") throw new DisconnectedError("Channel disconnected");
      if (!this.adapter.prepareWrite && (options.characteristicUuid !== undefined || options.withResponse !== undefined)) {
        throw new UnsupportedError("Targeted writes require a BLE channel");
      }
      const writer = await this.adapter.prepareWrite?.(options, signal);
      if (writer) progress?.setConfirmation(writer.confirmation);
      await this.performWrite(data, options.mode ?? "default", writer ?? this.adapter, signal, progress);
    });
  }

  private async performWrite(
    data: Uint8Array,
    mode: WriteMode,
    writer: Pick<WebPacketWriter, "sendPacket">,
    signal: AbortSignal,
    progress?: WriteProgress,
  ): Promise<void> {
    let modeCode = writeModes[mode];
    if (modeCode === undefined) {
      throw new InvalidArgumentError(`Unknown write mode: ${String(mode)}`);
    }
    let offset = 0;
    const timing = this.adapter.writeTiming;
    const stallMs = timing?.writeStallTimeoutMs || Infinity;
    let deadline = Date.now() + stallMs;
    for (;;) {
      throwIfAborted(signal);
      if (this.engine.isFreed || this.currentState !== "connected") {
        throw new DisconnectedError("Channel disconnected");
      }
      const step = this.engine.planNextWriteSlice(data.byteLength, offset, modeCode);
      if (step.kind === "done") {
        return;
      }
      if (step.kind === "error") {
        throw errorFromStatus(step.status, `Write failed with status ${step.status}`);
      }
      if (step.kind === "wait-backpressure" || step.kind === "wait-credit") {
        const remaining = deadline - Date.now();
        if (remaining <= 0) {
          const ivt = (mode === "default" ? this.adapter.defaultWriteMode : mode) === "ivt-ff03";
          if (step.kind !== "wait-credit" || !ivt || !timing?.ivtFallbackOnCreditTimeout) throw new TimeoutError("BLE write stalled");
          mode = "chunked";
          modeCode = writeModes.chunked;
          deadline = Date.now() + stallMs;
        } else await this.waitForEvent(this.writeWaiters, signal, Number.isFinite(remaining) ? remaining : undefined);
        continue;
      }
      const slice = data.subarray(step.start, step.end);
      progress?.startPacket(slice.length);
      try {
        const confirmed = await writer.sendPacket(slice, this.lifetime.signal, signal);
        progress?.completePacket(typeof confirmed === "number" ? confirmed : undefined);
        if (progress && typeof confirmed === "number" && confirmed < slice.length) {
          throw new IoError("Host completed a partial write");
        }
        this.engine.consumeWriteSlice();
        offset = step.end;
      } catch (error) {
        if (error instanceof PartialPacketWriteError) progress?.completePacket(error.confirmedBytes);
        else if (signal.aborted && (error === signal.reason || error instanceof Error && error.cause === signal.reason)) {
          progress?.completePacket(0);
        }
        this.engine.refundWriteCredit();
        throw error;
      }
      if (offset < data.byteLength && timing?.interChunkDelayMs) {
        const due = Date.now() + timing.interChunkDelayMs;
        while (this.currentState === "connected" && Date.now() < due) {
          await this.waitForEvent(this.writeWaiters, signal, due - Date.now());
        }
      }
      deadline = Date.now() + stallMs;
    }
  }

  async read(maxBytes = 65536, { timeoutMs = 30000, signal }: ReadOptions = {}): Promise<Uint8Array> {
    if (!Number.isSafeInteger(maxBytes) || maxBytes < 0) {
      throw new InvalidArgumentError("maxBytes must be a non-negative safe integer");
    }
    if (maxBytes === 0 && !this.adapter.pullMode) return new Uint8Array(0);
    let receivedEmpty = false;
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      throwIfAborted(signal);
      if (receivedEmpty) return new Uint8Array(0);
      const chunk = this.engine.tryRead(maxBytes);
      if (chunk.byteLength > 0) return chunk;
      if (this.engine.isFreed || this.currentState !== "connected") {
        throw new DisconnectedError("Channel disconnected");
      }
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw new TimeoutError(`Read timed out after ${timeoutMs} ms`);
      }
      this.requestRead(maxBytes, () => { receivedEmpty = true; });
      const outcome = await this.waitForEvent(this.readWaiters, signal, remaining);
      if (outcome === "timeout" && this.engine.bufferedLen() === 0) {
        throw new TimeoutError(`Read timed out after ${timeoutMs} ms`);
      }
    }
  }

  async readExact(
    length: number,
    { timeoutMs = 30000, signal }: ReadOptions = {},
  ): Promise<Uint8Array> {
    if (!Number.isSafeInteger(length) || length < 0) {
      throw new InvalidArgumentError("length must be a non-negative safe integer");
    }
    if (length === 0) return new Uint8Array(0);
    const output = new Uint8Array(length);
    let filled = 0;
    const deadline = Date.now() + timeoutMs;
    while (filled < length) {
      throwIfAborted(signal);
      const chunk = this.engine.tryRead(length - filled);
      if (chunk.byteLength > 0) {
        output.set(chunk, filled);
        filled += chunk.byteLength;
        continue;
      }
      if (this.engine.isFreed || this.currentState !== "connected") {
        throw new DisconnectedError("Channel disconnected before readExact completed");
      }
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw new TimeoutError(`readExact(${length}) timed out after ${timeoutMs} ms`);
      }
      this.requestRead(length - filled);
      const outcome = await this.waitForEvent(this.readWaiters, signal, remaining);
      if (outcome === "timeout" && this.engine.bufferedLen() === 0) {
        throw new TimeoutError(`readExact(${length}) timed out after ${timeoutMs} ms`);
      }
    }
    return output;
  }

  private requestRead(length: number, onEmpty?: () => void): void {
    if (this.readError) {
      const error = this.readError;
      this.readError = undefined;
      throw error;
    }
    this.adapter.requestRead?.(length, onEmpty);
  }

  async tryRead(maxBytes = 65536): Promise<Uint8Array> {
    if (!Number.isSafeInteger(maxBytes) || maxBytes < 0) {
      throw new InvalidArgumentError("maxBytes must be a non-negative safe integer");
    }
    const bytes = this.engine.tryRead(maxBytes);
    if (maxBytes && !bytes.length && this.currentState === "connected") this.requestRead(maxBytes);
    return bytes;
  }

  async clearReadBuffer(): Promise<void> {
    this.engine.clearReadBuffer();
  }

  watchPackets(options: WatchOptions = {}): ReadableStream<Packet> {
    if (this.currentState !== "connected") throw new DisconnectedError("Channel disconnected");
    return this.packets.watch(options);
  }

  watch({ signal, queueCapacity }: WatchOptions = {}): ReadableStream<Uint8Array> {
    if (queueCapacity !== undefined && (!Number.isSafeInteger(queueCapacity) || queueCapacity < 1)) {
      throw new RangeError("queueCapacity must be positive");
    }
    if (this.engine.isFreed || this.currentState !== "connected") {
      throw new DisconnectedError("Channel disconnected");
    }
    const watcherId = this.engine.openWatcher(queueCapacity ?? 0);
    if (watcherId === 0) {
      throw new DisconnectedError("Unable to open watcher on closed channel");
    }
    const drainChunkSize = Math.min(Math.max(queueCapacity ?? 65536, 1), 65536);
    let closed = false;
    let registration: WatcherRegistration | undefined;
    let onAbort: (() => void) | undefined;

    const cleanup = () => {
      if (closed) {
        return;
      }
      closed = true;
      if (onAbort) {
        signal?.removeEventListener("abort", onAbort);
      }
      if (registration) {
        this.watchers.delete(registration);
      }
      this.engine.closeWatcher(watcherId);
    };

    return new ReadableStream<Uint8Array>({
      start: controller => {
        if (signal?.aborted) {
          cleanup();
          controller.close();
          return;
        }
        onAbort = () => {
          cleanup();
          try {
            controller.close();
          } catch {
            // Stream already closed or errored.
          }
        };
        signal?.addEventListener("abort", onAbort, { once: true });

        registration = {
          id: watcherId,
          pump: () => {
            if (closed || this.engine.isFreed) {
              return;
            }
            while (!closed && this.engine.watcherBufferedLen(watcherId) > 0) {
              const chunk = this.engine.watcherTryRead(watcherId, drainChunkSize);
              if (chunk.byteLength === 0) {
                break;
              }
              try {
                controller.enqueue(chunk);
              } catch {
                cleanup();
                return;
              }
            }
          },
          closeOnDisconnect: () => {
            if (closed) {
              return;
            }
            cleanup();
            try {
              controller.close();
            } catch {
              // Stream already closed.
            }
          },
        };
        this.watchers.add(registration);
      },
      cancel: () => {
        cleanup();
      },
    });
  }

  watchState({ signal }: SignalOptions = {}): ReadableStream<ConnectionState> {
    let closed = false;
    let listener: ((state: ConnectionState) => void) | undefined;
    let onAbort: (() => void) | undefined;

    const cleanup = () => {
      if (closed) {
        return;
      }
      closed = true;
      if (listener) {
        this.stateListeners.delete(listener);
      }
      if (onAbort) {
        signal?.removeEventListener("abort", onAbort);
      }
    };

    return new ReadableStream<ConnectionState>({
      start: controller => {
        if (signal?.aborted) {
          cleanup();
          controller.close();
          return;
        }
        onAbort = () => {
          cleanup();
          try {
            controller.close();
          } catch {
            // Stream already closed.
          }
        };
        signal?.addEventListener("abort", onAbort, { once: true });
        listener = next => {
          if (closed) {
            return;
          }
          try {
            controller.enqueue(next);
            if (next === "disconnected") {
              cleanup();
              controller.close();
            }
          } catch {
            cleanup();
          }
        };
        this.stateListeners.add(listener);
        if (this.currentState === "disconnected") {
          listener("disconnected");
        }
      },
      cancel: () => {
        cleanup();
      },
    });
  }

  async setCustomFlow(flow: CustomFlowConfig | null, { signal }: SignalOptions = {}): Promise<void> {
    throwIfAborted(signal);
    if (this.engine.isFreed || this.currentState !== "connected") {
      throw new DisconnectedError("Channel disconnected");
    }
    if (flow === null) {
      this.engine.clearCustomFlow();
      this.customFlow = undefined;
      this.notifyWriteWaiters();
      return;
    }
    if (!Number.isSafeInteger(flow.initialCredits) || flow.initialCredits < 0) {
      throw new InvalidArgumentError("initialCredits must be a non-negative integer");
    }
    if (
      flow.initialMtu !== undefined &&
      (!Number.isSafeInteger(flow.initialMtu) || flow.initialMtu <= 0)
    ) {
      throw new InvalidArgumentError("initialMtu must be a positive integer");
    }
    this.customFlow = flow;
    const initialMtu = flow.initialMtu ?? 0;
    if (initialMtu > 0) {
      this.currentMaxPacketSize = initialMtu;
      this.engine.setMaxPacketSize(initialMtu);
    }
    this.engine.configureCustomFlow(flow.initialCredits, initialMtu);
    this.notifyWriteWaiters();
  }

  close(): Promise<void> {
    return (this.closing ??= this.performClose());
  }

  private async performClose(): Promise<void> {
    if (this.currentState === "connected") {
      this.terminal ??= Object.freeze({ kind: "localClose" });
      this.currentState = "disconnecting";
      const error = new DisconnectedError("Channel disconnected");
      this.writes.cancel(error);
      this.lifetime.abort(new DisconnectedError(error.message));
      this.emitState("disconnecting");
    }
    try {
      await this.adapter.close();
    } finally {
      this.handleDisconnected();
      this.engine.free();
    }
  }

  [Symbol.asyncDispose](): Promise<void> {
    return this.close();
  }
}
