import { DisconnectedError, InvalidArgumentError, PacketTooBigError, SerialWrites, UnsupportedError, WriteProgress,
  type ALLBlueChannel, type ConnectionState, type DisconnectReason, type CustomFlowConfig, type Packet, type ReadOptions,
  type SignalOptions, type WatchOptions, type WriteOptions, type WriteReportOptions } from "@allbluex/core";
import { netError } from "./host-call.js";
import type { HostSocket, SocketMessage } from "./net-host.js";
import { Ring, size } from "./ring.js";
import { Broadcast, writable } from "./streams.js";
import { bounded, check, Wakeup } from "./wait.js";

const dispose: typeof Symbol.asyncDispose = Symbol.asyncDispose ?? Symbol.for("Symbol.asyncDispose");

export function address(host: string, port: number) {
  if (!host?.trim() || !Number.isInteger(port) || port < 1 || port > 65535) {
    throw new InvalidArgumentError("A host and a valid destination port are required");
  }
}
export function exactBuffer(bytes: Uint8Array): ArrayBuffer {
  return bytes.buffer instanceof ArrayBuffer && bytes.byteOffset === 0 && bytes.byteLength === bytes.buffer.byteLength
    ? bytes.buffer : new Uint8Array(bytes).buffer;
}
type Flow = { config: CustomFlowConfig; credits: number; mtu: number | undefined };

export abstract class NetChannel implements ALLBlueChannel {
  private status: ConnectionState = "connecting";
  private terminal: DisconnectReason | undefined;
  private releases: (() => void)[] = [];
  get disconnectReason() { return this.status === "disconnected" ? this.terminal : undefined; }
  /** Release resources associated with this socket exactly once on termination. */
  onTerminal(release: () => void) {
    if (this.status === "disconnected") release();
    else this.releases.push(release);
  }
  /** Called by the bound network lease when the host confirms its loss. */
  networkLost() {
    if (this.terminal) return;
    this.terminal = Object.freeze({ kind: "networkLost" });
    this.failure = new DisconnectedError("Associated network lost");
    void this.close().catch(() => {});
  }
  private failure = new DisconnectedError("Socket disconnected");
  private ring: Ring;
  private data = new Broadcast<Uint8Array>();
  private packets = new Broadcast<Packet>(packet => ({ data: packet.data.slice() }));
  private states = new Broadcast<ConnectionState>();
  private reads = new Wakeup();
  private permits = new Wakeup();
  private pending = new Set<(error: Error) => void>();
  private flow: Flow | undefined;
  private readonly writes = new SerialWrites();
  readonly writable = writable(bytes => this.write(bytes), () => this.close());

  protected constructor(private socket: HostSocket, ringCapacity: number | undefined, private limit: number,
    private datagram: boolean, customFlow?: CustomFlowConfig) {
    this.ring = new Ring(ringCapacity ?? 65536);
    this.configure(customFlow ?? null);
  }
  protected listen() {
    this.socket.onError(this.onError);
    this.socket.onClose(this.onClose);
    this.socket.onMessage(this.onMessage);
  }
  protected connected() {
    if (this.status === "disconnected") throw this.failure;
    this.status = "connected";
    this.states.send(this.status);
  }
  protected whileOpen<T>(start: () => Promise<T>): Promise<T> {
    let fail: (error: Error) => void;
    return new Promise<T>((resolve, reject) => {
      if (this.status === "disconnected") throw this.failure;
      this.pending.add(fail = reject);
      start().then(resolve, reject);
    }).finally(() => this.pending.delete(fail));
  }
  protected observeMessage(_event: SocketMessage) {}
  private onMessage = (event: SocketMessage) => {
    if (this.status === "disconnected" || this.status === "disconnecting") return;
    this.observeMessage(event);
    const bytes = new Uint8Array(event.message);
    this.ring.append(bytes);
    this.data.send(bytes);
    this.packets.send({ data: bytes });
    this.reads.wake();
    if (!this.flow) return;
    try {
      const decision = this.flow.config.parsePacket(bytes);
      this.flow.credits = Math.max(0, this.flow.credits + (decision.creditDelta ?? 0));
      if (decision.newMtu !== undefined) this.flow.mtu = size(decision.newMtu, 1);
      this.permits.wake();
    } catch (error) { this.onError(error); }
  };
  private onError = (error: unknown) => {
    if (this.terminal) return;
    this.failure = netError(error);
    this.terminal = Object.freeze({ kind: "transportError", status: this.failure.status, message: this.failure.message });
    void this.close().catch(() => {});
  };
  private onClose = () => {
    if (this.status === "disconnected") return;
    this.terminal ??= Object.freeze({ kind: "unknown" });
    this.status = "disconnected";
    this.socket.offClose?.(this.onClose);
    this.socket.offError?.(this.onError);
    this.socket.offMessage?.(this.onMessage);
    this.states.send(this.status);
    this.states.close();
    this.data.close();
    this.packets.close();
    this.reads.wake();
    this.permits.wake();
    this.writes.cancel(this.failure);
    for (const fail of this.pending) fail(this.failure);
    this.pending.clear();
    for (const release of this.releases.splice(0)) release();
  };
  get state() { return this.status; }
  get maxPacketSize() { return Math.min(this.limit, this.flow?.mtu ?? Infinity); }
  private ensureConnected() {
    if (this.status !== "connected") throw this.failure;
  }
  private configure(config: CustomFlowConfig | null) {
    this.flow = config ? { config, credits: size(config.initialCredits),
      mtu: config.initialMtu === undefined ? undefined : size(config.initialMtu, 1) } : undefined;
    this.permits.wake();
  }
  async setCustomFlow(config: CustomFlowConfig | null, { signal }: SignalOptions = {}) {
    check(signal);
    this.ensureConnected();
    this.configure(config);
  }
  protected abstract transmit(buffer: ArrayBuffer): void | Promise<void>;
  write(bytes: Uint8Array, options: WriteOptions = {}) {
    const op = this.writes.run(options.signal, signal => this.send(bytes, { ...options, signal }));
    return bounded(() => op, options.signal);
  }
  writeReport(bytes: Uint8Array, options: WriteReportOptions = {}) {
    const payload = new Uint8Array(bytes);
    const progress = new WriteProgress(payload.byteLength, "driverAccepted", false, options.onSubmitted);
    return this.writes.run(undefined, signal => this.send(payload, { ...options, signal }, progress))
      .then(() => progress.result(), error => progress.failure(error));
  }
  cancelWrites(): void { this.writes.cancel(); }
  private async send(bytes: Uint8Array, { signal, mode = "default" }: WriteOptions, progress?: WriteProgress) {
    if (mode === "ivt-ff03") throw new UnsupportedError("IVT flow requires BLE");
    let offset = 0;
    do {
      check(signal);
      this.ensureConnected();
      const flow = mode === "default" || mode === "custom-flow" ? this.flow : undefined;
      if (!flow && mode === "custom-flow") throw new UnsupportedError("Custom flow is not configured");
      const limit = Math.min(this.limit, flow?.mtu ?? Infinity);
      if ((this.datagram || mode === "single-packet") && bytes.length > limit) {
        throw new PacketTooBigError("Payload exceeds the packet limit");
      }
      if (flow && flow.credits <= 0) { await this.permits.wait(signal); continue; }
      const chunk = bytes.subarray(offset, offset + limit);
      if (flow) flow.credits--;
      progress?.startPacket(chunk.length);
      try { await this.whileOpen(async () => this.transmit(exactBuffer(chunk))); }
      catch (error) { if (flow) flow.credits++; throw netError(error); }
      progress?.completePacket();
      offset += chunk.length;
      check(signal);
      if (offset === bytes.length) return;
    } while (true);
  }
  private async receive(limit: number, deadline: number, signal?: AbortSignal) {
    check(signal);
    size(limit);
    while (limit > 0 && !this.ring.length) {
      this.ensureConnected();
      await this.reads.wait(signal, deadline);
    }
    return this.ring.take(limit);
  }
  read(limit = 65536, { timeoutMs = 30000, signal }: ReadOptions = {}) {
    return this.receive(limit, Date.now() + timeoutMs, signal);
  }
  async readExact(length: number, { timeoutMs = 30000, signal }: ReadOptions = {}) {
    check(signal);
    const result = new Uint8Array(size(length));
    const deadline = Date.now() + timeoutMs;
    for (let offset = 0; offset < length;) {
      const chunk = await this.receive(length - offset, deadline, signal);
      result.set(chunk, offset);
      offset += chunk.length;
    }
    return result;
  }
  async tryRead(limit = 65536) { return this.ring.take(limit); }
  async clearReadBuffer() { this.ring.clear(); }
  watch({ signal, queueCapacity = 64 }: WatchOptions = {}) {
    return this.data.watch(signal, size(queueCapacity, 1));
  }
  watchPackets({ signal, queueCapacity = 64 }: WatchOptions = {}) {
    return this.packets.watch(signal, size(queueCapacity, 1));
  }
  watchState({ signal }: SignalOptions = {}) { return this.states.watch(signal, 8, this.status); }
  async close() {
    if (this.status === "disconnected" || this.status === "disconnecting") return;
    this.terminal ??= Object.freeze({ kind: "localClose" });
    this.status = "disconnecting";
    this.states.send(this.status);
    try { this.socket.close(); }
    catch (error) { throw netError(error); }
    finally { this.onClose(); }
  }
  [dispose]() { return this.close(); }
}
