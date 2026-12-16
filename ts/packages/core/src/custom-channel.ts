import { abortable } from "./abort.js";
import type { BleChannel, BleMtu, GattReadOptions } from "./ble-channel.js";
import { DatagramQueue, Ring, size } from "./byte-ring.js";
import { Broadcast, readable, writable } from "./channel-streams.js";
import type { ALLBlueChannel, ConnectionState, DisconnectReason, Packet, ReadOptions, SignalOptions,
  WatchOptions, WriteOptions, WriteReport, WriteReportOptions } from "./channel.js";
import type { CustomEndpoint, CustomGatt, DriverSink } from "./custom-endpoint.js";
import { DisconnectedError, InvalidArgumentError, IoError, PacketTooBigError, TimeoutError,
  UnsupportedError, abortError, throwIfAborted } from "./errors.js";
import type { CustomFlowConfig } from "./flow.js";
import { openWithRetry, type OpenOptions } from "./open-retry.js";
import { SerialWrites, WriteProgress } from "./write-lifecycle.js";

const dispose: typeof Symbol.asyncDispose = Symbol.asyncDispose ?? Symbol.for("Symbol.asyncDispose");
type Flow = { credits: number; mtu?: number; parsePacket?: CustomFlowConfig["parsePacket"] };

export function openCustomEndpoint(endpoint: CustomEndpoint, options: OpenOptions = {}): Promise<ALLBlueChannel> {
  return openWithRetry(options, async () => endpoint, async (target, signal) => {
    if (!target.driver) throw new InvalidArgumentError("Missing custom driver");
    if (target.ownership === "transferred" && !target.driver.close) {
      throw new InvalidArgumentError("Transferred driver requires close");
    }
    const channel = target.driver.gatt ? new CustomBleChannel(target, target.driver.gatt) : new CustomChannel(target);
    try { await channel.attach(signal); return channel; }
    catch (error) { await channel.close().catch(() => {}); throw error; }
  }, () => false);
}

class ChannelWakeup {
  private readonly waiters = new Set<() => void>();
  wake(): void { for (const waiter of this.waiters) waiter(); }
  wait(signal?: AbortSignal, deadline = Infinity): Promise<void> {
    return new Promise((resolve, reject) => {
      throwIfAborted(signal);
      if (Date.now() >= deadline) throw new TimeoutError("Channel read timed out");
      let timer: ReturnType<typeof setTimeout> | undefined;
      const cleanup = () => {
        this.waiters.delete(ready);
        signal?.removeEventListener("abort", abort);
        clearTimeout(timer);
      };
      const ready = () => { cleanup(); resolve(); };
      const abort = () => { cleanup(); reject(abortError(signal)); };
      this.waiters.add(ready);
      signal?.addEventListener("abort", abort, { once: true });
      if (Number.isFinite(deadline)) timer = setTimeout(() => {
        cleanup(); reject(new TimeoutError("Channel read timed out"));
      }, deadline - Date.now());
    });
  }
}

class CustomChannel implements ALLBlueChannel {
  readonly writable = writable(bytes => this.write(bytes), () => this.close());
  private readonly ring: Ring | DatagramQueue;
  private readonly data = new Broadcast<Uint8Array>();
  private readonly packets = new Broadcast<Packet>(packet => ({ ...packet, data: new Uint8Array(packet.data) }));
  private readonly states = new Broadcast<ConnectionState>();
  private readonly reads = new ChannelWakeup();
  private readonly permits = new ChannelWakeup();
  private readonly writes = new SerialWrites();
  protected readonly lifetime = new AbortController();
  private readonly ivt: Flow = { credits: 0 };
  private flow: Flow | undefined;
  private status: ConnectionState = "connecting";
  private reason?: DisconnectReason;
  private attaching = false;
  private attached = false;
  private closing?: Promise<void>;

  constructor(private readonly endpoint: CustomEndpoint) {
    size(endpoint.driver.maxPacketSize, 1);
    const capacity = endpoint.ringCapacity ?? 65536;
    this.ring = endpoint.framing === "datagram" ? new DatagramQueue(capacity) : new Ring(capacity);
    this.configureFlow(endpoint.customFlow ?? null);
  }

  async attach(signal?: AbortSignal): Promise<void> {
    throwIfAborted(signal);
    this.attaching = this.attached = true;
    try { await this.endpoint.driver.attach(this.sink); }
    finally { this.attaching = false; }
    if (this.reason) throw new DisconnectedError("Custom driver disconnected during attach");
    this.status = "connected";
  }

  private readonly sink: DriverSink = {
    push: (data, source) => {
      if (this.reason) return;
      this.ring.append(data);
      this.data.send(data);
      this.packets.send({ ...source, data });
      this.reads.wake();
    },
    pushFlowControl: data => {
      if (this.reason) return;
      if (data.length >= 2 && data[0] === 1) this.ivt.credits += data[1];
      if (data.length >= 3 && data[0] === 2) {
        const mtu = data[1] | data[2] << 8;
        if (mtu) this.ivt.mtu = mtu;
      }
      if (this.flow?.parsePacket) {
        try {
          const decision = this.flow.parsePacket(data);
          this.flow.credits = Math.max(0, this.flow.credits + (decision.creditDelta ?? 0));
          if (decision.newMtu !== undefined) this.flow.mtu = size(decision.newMtu, 1);
        } catch (error) {
          this.sink.disconnect({ kind: "transportError", message: String(error) });
        }
      }
      this.packets.send({ kind: "flowControl", data });
      this.permits.wake();
    },
    notifyWriteReady: () => this.permits.wake(),
    disconnect: reason => {
      this.seal(reason);
      if (!this.attaching) void this.close().catch(() => {});
    },
  };

  get state(): ConnectionState { return this.status; }
  get disconnectReason(): DisconnectReason | undefined { return this.reason; }
  get maxPacketSize(): number { return size(this.endpoint.driver.maxPacketSize, 1); }

  protected connected(): void {
    if (this.status !== "connected") throw new DisconnectedError("Custom channel disconnected");
  }

  private async receive(limit: number, signal: AbortSignal | undefined, deadline: number): Promise<Uint8Array> {
    size(limit);
    throwIfAborted(signal);
    while (limit > 0 && !this.ring.length) {
      this.connected();
      await this.reads.wait(signal, deadline);
    }
    return this.ring.take(limit);
  }

  read(maxBytes = 65536, { timeoutMs = 30000, signal }: ReadOptions = {}) {
    return this.receive(maxBytes, signal, Date.now() + size(timeoutMs));
  }

  async readExact(length: number, { timeoutMs = 30000, signal }: ReadOptions = {}) {
    const deadline = Date.now() + size(timeoutMs);
    const result = new Uint8Array(size(length));
    throwIfAborted(signal);
    for (let offset = 0; offset < length;) {
      const chunk = await this.receive(length - offset, signal, deadline);
      result.set(chunk, offset);
      offset += chunk.length;
    }
    return result;
  }

  async tryRead(maxBytes = 65536) { return this.ring.take(maxBytes); }
  async clearReadBuffer() { this.ring.clear(); }
  watch({ signal, queueCapacity = 256 }: WatchOptions = {}) { return this.data.watch(signal, size(queueCapacity, 1)); }
  watchPackets({ signal, queueCapacity = 256 }: WatchOptions = {}) { return this.packets.watch(signal, size(queueCapacity, 1)); }
  watchState({ signal }: SignalOptions = {}) { return this.states.watch(signal, 8, this.status); }

  private configureFlow(config: CustomFlowConfig | null): void {
    if (!config) this.flow = undefined;
    else this.flow = {
      credits: size(config.initialCredits),
      ...(config.initialMtu !== undefined && { mtu: size(config.initialMtu, 1) }),
      parsePacket: config.parsePacket,
    };
    this.permits.wake();
  }

  async setCustomFlow(config: CustomFlowConfig | null, { signal }: SignalOptions = {}) {
    throwIfAborted(signal);
    this.connected();
    this.configureFlow(config);
  }

  async write(data: Uint8Array, { signal, ...options }: WriteOptions = {}): Promise<void> {
    const report = await abortable(signal, () => this.queueWrite(data, options, signal));
    if (report.error) throw report.error;
  }

  writeReport(data: Uint8Array, options: WriteReportOptions = {}) { return this.queueWrite(data, options); }
  cancelWrites(): void { this.writes.cancel(); }

  private queueWrite(data: Uint8Array, options: WriteReportOptions, signal?: AbortSignal): Promise<WriteReport> {
    if (!(data instanceof Uint8Array)) return Promise.reject(new InvalidArgumentError("Expected bytes to write"));
    const payload = new Uint8Array(data);
    const progress = new WriteProgress(payload.length, this.endpoint.confirmation ?? "driverAccepted",
      this.endpoint.observesSubmission === true, options.onSubmitted);
    return this.writes.run(signal, scope => this.send(payload, options, scope, progress))
      .then(() => progress.result(), error => progress.failure(error));
  }

  private async send(bytes: Uint8Array, options: WriteReportOptions, signal: AbortSignal, progress: WriteProgress) {
    const mode = (options.mode === "default" ? undefined : options.mode) ?? this.endpoint.writeMode ?? "default";
    const { characteristicUuid, withResponse } = options;
    if ((characteristicUuid !== undefined || withResponse !== undefined) && !this.endpoint.driver.gatt) {
      throw new UnsupportedError("Targeted writes require a custom GATT driver");
    }
    const datagram = this.endpoint.framing === "datagram";
    let offset = 0;
    do {
      this.connected();
      throwIfAborted(signal);
      const flow = mode === "ivt-ff03" ? this.ivt : mode === "custom-flow" || mode === "default" ? this.flow : undefined;
      if (mode === "custom-flow" && !flow) throw new UnsupportedError("Custom flow is not configured");
      const limit = Math.min(this.maxPacketSize, flow?.mtu ?? Infinity);
      if ((datagram || mode === "single-packet") && bytes.length > limit) {
        throw new PacketTooBigError("Payload exceeds the packet limit");
      }
      if (this.endpoint.driver.writeReady === false || flow && flow.credits <= 0) {
        await this.permits.wait(signal);
        continue;
      }
      const packet = bytes.subarray(offset, offset + limit);
      if (!packet.length && !datagram) return;
      if (flow) flow.credits--;
      progress.startPacket(packet.length);
      let active = true;
      try {
        const result = await abortable(this.lifetime.signal, async () => this.endpoint.driver.writePacket(packet,
          { signal, submitted: () => { if (active) progress.submitted(); } },
          { ...(characteristicUuid !== undefined && { characteristicUuid }), ...(withResponse !== undefined && { withResponse }) }));
        const report = typeof result === "number" ? { confirmedBytes: result } : result;
        progress.completePacket(report.confirmedBytes, report.deliveryUnknown);
        if (report.error) throw report.error;
        if (report.confirmedBytes !== packet.length) throw new IoError("Custom driver completed a partial write");
      } catch (error) {
        if (flow) flow.credits++;
        throw error;
      } finally { active = false; }
      offset += packet.length;
      throwIfAborted(signal);
      if (offset === bytes.length) return;
    } while (true);
  }

  private seal(reason: DisconnectReason): void {
    if (this.reason) return;
    this.reason = Object.freeze({ ...reason });
    this.status = "disconnected";
    const failure = new DisconnectedError("Custom channel disconnected");
    this.writes.cancel(failure);
    this.lifetime.abort(failure);
    this.states.send(this.status);
    this.states.close();
    this.data.close();
    this.packets.close();
    this.reads.wake();
    this.permits.wake();
  }

  close(): Promise<void> {
    this.seal({ kind: "localClose" });
    return this.closing ??= Promise.resolve().then(async () => {
      if (!this.attached) return;
      try { await this.endpoint.driver.detach(this.sink); }
      finally {
        if (this.endpoint.ownership === "transferred") await this.endpoint.driver.close?.();
      }
    });
  }

  [dispose](): Promise<void> { return this.close(); }
}

class CustomBleChannel extends CustomChannel implements BleChannel {
  constructor(endpoint: CustomEndpoint, private readonly gatt: CustomGatt) { super(endpoint); }
  async readCharacteristic(uuid: string, options?: GattReadOptions) { this.connected(); return this.gatt.readCharacteristic(uuid, options); }
  async profileInfo() { this.connected(); return this.gatt.profileInfo(); }
  async mtu() { this.connected(); return this.gatt.mtu(); }
  watchMtu(options?: SignalOptions) {
    this.connected();
    if (!this.gatt.watchMtu) throw new UnsupportedError("Custom driver does not observe MTU changes");
    const lifetime = this.lifetime.signal;
    const signal = options?.signal;
    if (signal?.aborted) return readable<BleMtu>(sink => sink.close(), () => {});
    const reader = this.gatt.watchMtu(options).getReader();
    let ended = false;
    let stop: () => void;
    function detach() {
      ended = true;
      lifetime.removeEventListener("abort", stop);
      signal?.removeEventListener("abort", stop);
    }
    async function cancel() {
      if (ended) return;
      detach();
      try { await reader.cancel(); } finally { reader.releaseLock(); }
    }
    return readable<BleMtu>(sink => {
      stop = () => {
        if (ended) return;
        sink.close();
        void cancel().catch(() => {});
      };
      lifetime.addEventListener("abort", stop);
      signal?.addEventListener("abort", stop);
      if (lifetime.aborted || signal?.aborted) stop();
    }, cancel, 1, async sink => {
      if (ended) return;
      try {
        const result = await reader.read();
        if (ended) return;
        if (!result.done) { sink.enqueue(result.value); return; }
        sink.close();
      } catch (error) {
        if (ended) return;
        sink.error(error);
      }
      detach();
      reader.releaseLock();
    });
  }
}
