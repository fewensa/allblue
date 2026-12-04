import { DisconnectedError, NotFoundError, PacketTooBigError, SerialWrites, UnsupportedError, TimeoutError, WriteProgress,
  type BleChannel, type BleMtu, type GattReadOptions, type BleEndpoint,
  type ConnectionState, type DisconnectReason, type CustomFlowConfig, type ReadOptions, type SignalOptions, type WatchOptions,
  type WriteMode, type WriteOptions, type WriteReportOptions } from "@allbluex/core";
import { GattReads, readTarget } from "./gatt-read.js";
import { call, type MiniAppBleApi, type ValueEvent } from "./host.js";
import { noResponse, notifies, uuid, type Handles } from "./profile.js";
import { Ring, size } from "./ring.js";
import { router } from "./router.js";
import { Broadcast, writable } from "./streams.js";
import { bounded, check, Wakeup } from "./wait.js";

const dispose: typeof Symbol.asyncDispose = Symbol.asyncDispose ?? Symbol.for("Symbol.asyncDispose");
export type MiniAppWriteType = "write" | "writeNoResponse" | "omit";
export interface MiniAppBleEndpoint extends BleEndpoint { writeType?: MiniAppWriteType }
export interface MiniAppBleWriteOptions extends Omit<WriteOptions, "mode"> {
  mode?: WriteMode | "passthrough";
  writeType?: MiniAppWriteType;
}
export type MiniAppBleWriteReportOptions = Omit<MiniAppBleWriteOptions, "signal"> & Pick<WriteReportOptions, "onSubmitted">;
type Balance = { credits: number; mtu: number | undefined };

export class MiniAppBleChannel implements BleChannel {
  private status: ConnectionState = "connected";
  private terminal: DisconnectReason | undefined;
  get disconnectReason() { return this.status === "disconnected" ? this.terminal : undefined; }
  get state() { return this.status; }
  private ring: Ring;
  private data = new Broadcast<Uint8Array>();
  private states = new Broadcast<ConnectionState>();
  private reads = new Wakeup();
  private permits = new Wakeup();
  private ivt: Balance = { credits: 0, mtu: undefined };
  private custom: (Balance & { config: CustomFlowConfig }) | undefined;
  private linkPayload?: number;
  private mtuEvents = 0;
  private limits = new Broadcast<BleMtu>(value => ({ ...value }));
  private gatt: GattReads;
  private readonly writes = new SerialWrites();
  private readonly lifetime = new AbortController();
  private closing: Promise<void> | undefined;
  readonly writable: WritableStream<Uint8Array>;

  constructor(private api: MiniAppBleApi, private deviceId: string, private ep: MiniAppBleEndpoint,
    private handles: Handles, private android: boolean) {
    this.gatt = new GattReads(api);
    this.ring = new Ring(ep.ringCapacity ?? 65536);
    if (ep.overrideChunkSize !== undefined) size(ep.overrideChunkSize, 1);
    this.configureFlow(ep.customFlow ?? null);
    this.writable = writable(bytes => this.write(bytes), () => this.close());
  }
  private address(characteristicId: string) {
    return { deviceId: this.deviceId, serviceId: this.handles.serviceId, characteristicId };
  }
  private connected() {
    if (this.state !== "connected") throw new DisconnectedError("BLE device disconnected");
  }
  async start(preferredMtu: number, guard: <T>(op: () => Promise<T>) => Promise<T>) {
    router(this.api).attach(this.deviceId, this, this.android);
    if (this.android && this.api.setBLEMTU) {
      const mtu = Math.max(23, Math.min(512, Math.round(preferredMtu) || 247));
      const previousEvents = this.mtuEvents;
      const result = await guard(() => call(this.api, "setBLEMTU", { deviceId: this.deviceId, mtu }).catch(() => null));
      if (result?.mtu !== undefined && this.mtuEvents === previousEvents) this.mtuChanged(result.mtu);
    }
    const { flow, input } = this.handles;
    for (const id of new Set([flow?.uuid, input && notifies(input) ? input.uuid : undefined])) {
      this.connected();
      if (id) await guard(() => call(this.api, "notifyBLECharacteristicValueChange", { ...this.address(id), state: true }));
    }
    this.connected();
  }
  private snapshot(): BleMtu {
    return {
      ...(this.linkPayload !== undefined && { attMtu: this.linkPayload + 3, maxWritePayload: this.linkPayload }),
      ...(this.ivt.mtu !== undefined && { peerLimit: this.ivt.mtu }),
      effectivePayload: this.maxPacketSize,
    };
  }
  async profileInfo() {
    this.connected();
    const h = this.handles;
    return { serviceUuid: uuid(h.serviceId), writeUuid: uuid(h.write.uuid),
      ...(h.input && notifies(h.input) && { notifyUuid: uuid(h.input.uuid) }),
      ...(h.flow && { flowUuid: uuid(h.flow.uuid) }),
      writeWithResponse: this.ep.writeType === "write" || (this.ep.writeType !== "writeNoResponse"
        && (h.withResponse ?? this.ep.writeWithResponse ?? !noResponse(h.write))), writeMode: this.mode() };
  }
  async mtu() { this.connected(); return this.snapshot(); }
  watchMtu({ signal }: SignalOptions = {}) {
    this.connected();
    if (!this.android || !this.api.onBLEMTUChange) throw new UnsupportedError("Host cannot observe MTU changes");
    return this.limits.watch(signal, 64, this.snapshot());
  }
  async readCharacteristic(characteristic: string, { serviceUuid, timeoutMs = 30000, signal }: GattReadOptions = {}) {
    const deadline = Date.now() + size(timeoutMs);
    const guard = <T>(op: () => Promise<T>) => {
      this.connected();
      return bounded(op, signal, deadline);
    };
    const address = await readTarget(this.api, this.deviceId, this.handles, characteristic, serviceUuid, guard);
    this.connected();
    return this.gatt.request(address, deadline, signal);
  }
  mtuChanged(att: number) {
    if (this.android && Number.isInteger(att) && att >= 23) {
      this.mtuEvents++;
      if (this.linkPayload === att - 3) return;
      this.linkPayload = att - 3;
      this.limits.send(this.snapshot());
    }
  }
  value(event: ValueEvent) {
    if (this.state !== "connected" || this.gatt.value(event) || uuid(event.serviceId) !== uuid(this.handles.serviceId)) return;
    const id = uuid(event.characteristicId);
    const packet = new Uint8Array(event.value);
    const { flow, input } = this.handles;
    if (flow && id === uuid(flow.uuid)) {
      if (packet[0] === 1 && packet.length >= 2) this.ivt.credits += packet[1];
      if (packet[0] === 2 && packet.length >= 3) {
        const previous = this.ivt.mtu;
        this.ivt.mtu = (packet[1] | packet[2] << 8) || undefined;
        if (previous !== this.ivt.mtu) this.limits.send(this.snapshot());
      }
      const custom = this.custom;
      if (custom) {
        try {
          const decision = custom.config.parsePacket(packet);
          custom.credits = Math.max(0, custom.credits + (decision.creditDelta ?? 0));
          if (decision.newMtu && Number.isSafeInteger(decision.newMtu) && decision.newMtu > 0) custom.mtu = decision.newMtu;
        } catch (error) {
          this.terminal ??= Object.freeze({ kind: "transportError", message: String(error) });
          void this.close().catch(() => {});
        }
      }
      this.permits.wake();
    }
    if (input && id === uuid(input.uuid) && packet.length) {
      this.ring.append(packet);
      this.data.send(packet);
      this.reads.wake();
    }
  }
  private mode(requested?: WriteMode): WriteMode {
    let mode = !requested || requested === "default" ? this.ep.writeMode : requested;
    if (!mode || mode === "default") mode = this.custom ? "custom-flow" : this.handles.ivt ? "ivt-ff03" : "chunked";
    return mode === "ivt-ff03" && !this.handles.flow ? "chunked" : mode;
  }
  private packetSize(mode: WriteMode) {
    const peer = mode === "ivt-ff03" ? this.ivt.mtu : mode === "custom-flow" ? this.custom?.mtu : undefined;
    const limit = this.linkPayload ?? this.ep.overrideChunkSize ?? peer ?? 20;
    return Math.min(limit, this.ep.overrideChunkSize ?? Infinity, peer ?? Infinity);
  }
  get maxPacketSize() { return this.packetSize(this.mode()); }
  write(bytes: Uint8Array, options: MiniAppBleWriteOptions = {}) {
    return bounded(() => this.enqueueWrite(bytes, options), options.signal);
  }
  writeReport(bytes: Uint8Array, options: MiniAppBleWriteReportOptions = {}) {
    const payload = new Uint8Array(bytes);
    const progress = new WriteProgress(payload.byteLength, "driverAccepted", false, options.onSubmitted);
    return this.enqueueWrite(payload, options, progress).then(() => progress.result(), error => progress.failure(error));
  }
  cancelWrites(): void { this.writes.cancel(); }
  private enqueueWrite(bytes: Uint8Array, options: MiniAppBleWriteOptions, progress?: WriteProgress) {
    return this.writes.run(options.signal, async signal => {
      this.connected();
      const { mode, withResponse, characteristicUuid } = options;
      const writeType = options.writeType ?? (withResponse === undefined ? this.ep.writeType
        : withResponse ? "write" : "writeNoResponse");
      const target = await this.writeTarget(characteristicUuid, writeType, signal);
      if (mode === "passthrough") {
        progress?.startPacket(bytes.length);
        await this.writePacket(bytes, target.uuid, target.writeType);
        progress?.completePacket();
      } else {
        await this.send(bytes, this.mode(mode), target.uuid, target.writeType, signal, progress);
      }
      check(signal);
    });
  }
  private async writeTarget(id: string | undefined, writeType: MiniAppWriteType | undefined, signal: AbortSignal) {
    let target = this.handles.write;
    if (id !== undefined && uuid(id) !== uuid(target.uuid)) {
      const { characteristics } = await bounded(() => call(this.api, "getBLEDeviceCharacteristics", {
        deviceId: this.deviceId, serviceId: this.handles.serviceId,
      }), signal);
      const found = characteristics.find(item => uuid(item.uuid) === uuid(id));
      if (!found) throw new NotFoundError("Writable characteristic is absent from the selected BLE service");
      target = found;
    }
    writeType ??= target === this.handles.write ? undefined : noResponse(target) ? "writeNoResponse" : "write";
    if (id !== undefined && (!target.properties.write && !noResponse(target) ||
      writeType === "write" && !target.properties.write || writeType === "writeNoResponse" && !noResponse(target))) {
      throw new UnsupportedError("BLE characteristic does not support the requested write property");
    }
    check(signal);
    return { uuid: target.uuid, writeType };
  }
  private async writePacket(chunk: Uint8Array, characteristic: string, requested?: MiniAppWriteType) {
    const value = chunk.byteOffset === 0 && chunk.byteLength === chunk.buffer.byteLength && chunk.buffer instanceof ArrayBuffer
      ? chunk.buffer : chunk.slice().buffer;
    const withResponse = this.handles.withResponse ?? this.ep.writeWithResponse;
    const writeType = requested ?? (withResponse === undefined ? "omit" : withResponse ? "write" : "writeNoResponse");
    await bounded(() => call(this.api, "writeBLECharacteristicValue", {
      ...this.address(characteristic), value, ...(writeType !== "omit" && { writeType }),
    }), this.lifetime.signal);
  }
  private async send(bytes: Uint8Array, mode: WriteMode, characteristic: string, writeType: MiniAppWriteType | undefined,
    signal: AbortSignal, progress?: WriteProgress) {
    if (mode === "single-packet" && bytes.length > this.packetSize(mode)) throw new PacketTooBigError("Payload exceeds MTU");
    let offset = 0;
    const stallMs = this.ep.writeStallTimeoutMs || Infinity;
    let deadline = Date.now() + stallMs;
    while (offset < bytes.length) {
      this.connected();
      check(signal);
      const balance = mode === "ivt-ff03" ? this.ivt : mode === "custom-flow" ? this.custom : undefined;
      if (mode === "custom-flow" && !balance) throw new UnsupportedError("Custom flow is not configured");
      if (balance && balance.credits <= 0) {
        try {
          await this.permits.wait(signal, deadline);
        } catch (error) {
          check(signal);
          this.connected();
          if (!(error instanceof TimeoutError) || mode !== "ivt-ff03" || !this.ep.ivtFallbackOnCreditTimeout) throw error;
          mode = "chunked";
        }
        continue;
      }
      const chunk = bytes.subarray(offset, offset + this.packetSize(mode));
      if (balance) balance.credits--;
      progress?.startPacket(chunk.length);
      try {
        await this.writePacket(chunk, characteristic, writeType);
      } catch (error) { if (balance) balance.credits++; throw error; }
      progress?.completePacket();
      offset += chunk.length;
      if (offset < bytes.length && this.ep.interChunkDelayMs) {
        const due = Date.now() + this.ep.interChunkDelayMs;
        while (Date.now() < due) {
          this.connected();
          try { await this.permits.wait(signal, due); }
          catch (error) { check(signal); if (!(error instanceof TimeoutError)) throw error; }
        }
      }
      deadline = Date.now() + stallMs;
    }
  }
  private async receive(limit: number, deadline: number, signal?: AbortSignal) {
    check(signal);
    size(limit);
    let request = true;
    while (limit > 0 && this.ring.length === 0) {
      this.connected();
      const input = this.handles.input;
      if (request && input?.properties.read && !notifies(input)) {
        request = false;
        const value = await this.gatt.request(this.address(input.uuid), deadline, signal);
        if (value.length) {
          this.ring.append(value);
          this.data.send(value);
          this.reads.wake();
        }
      } else {
        await this.reads.wait(signal, deadline);
      }
    }
    return this.ring.take(limit);
  }
  read(limit = 65536, { timeoutMs = 30000, signal }: ReadOptions = {}) {
    return this.receive(limit, Date.now() + timeoutMs, signal);
  }
  async readExact(length: number, { timeoutMs = 30000, signal }: ReadOptions = {}) {
    const out = new Uint8Array(size(length));
    const deadline = Date.now() + timeoutMs;
    for (let offset = 0; offset < length;) {
      const chunk = await this.receive(length - offset, deadline, signal);
      out.set(chunk, offset);
      offset += chunk.length;
    }
    return out;
  }
  async tryRead(limit = 65536) { return this.ring.take(limit); }
  async clearReadBuffer() { this.ring.clear(); }
  watch({ signal, queueCapacity = 64 }: WatchOptions = {}) {
    return this.data.watch(signal, size(queueCapacity, 1));
  }
  watchState({ signal }: SignalOptions = {}) { return this.states.watch(signal, 8, this.state); }
  private configureFlow(config: CustomFlowConfig | null) {
    this.custom = config ? { config, credits: size(config.initialCredits),
      mtu: config.initialMtu === undefined ? undefined : size(config.initialMtu, 1) } : undefined;
    this.permits.wake();
  }
  async setCustomFlow(config: CustomFlowConfig | null, { signal }: SignalOptions = {}) {
    check(signal);
    this.connected();
    this.configureFlow(config);
  }
  disconnected() {
    if (this.status === "disconnected") return;
    this.terminal ??= Object.freeze({ kind: "bluetoothLinkLost" });
    this.status = "disconnected";
    const failure = new DisconnectedError("BLE device disconnected");
    this.writes.cancel(failure);
    this.lifetime.abort(failure);
    router(this.api).release(this.deviceId);
    this.states.send(this.status);
    this.states.close();
    this.data.close();
    this.limits.close();
    this.gatt.close();
    this.reads.wake();
    this.permits.wake();
  }
  close(): Promise<void> {
    if (this.closing) return this.closing;
    if (this.state === "disconnected") return Promise.resolve();
    this.terminal ??= Object.freeze({ kind: "localClose" });
    this.status = "disconnecting";
    this.gatt.close();
    this.states.send(this.status);
    this.reads.wake();
    this.permits.wake();
    this.closing = call(this.api, "closeBLEConnection", { deviceId: this.deviceId }).then(() => {}).finally(() => this.disconnected());
    return this.closing;
  }
  [dispose]() { return this.close(); }
}
