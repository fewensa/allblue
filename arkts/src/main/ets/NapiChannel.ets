import type { ChannelSnapshot, NativeArguments, NativeEvent, NativeHandle, NativeModule, NativePacket,
  OpenResult } from 'liballblue_ohos_napi.so';
import { AbortSignal, abortable, throwIfAborted } from './Cancellation';
import { Packet } from './ChannelTypes';
import { NativeBleChannel, NativeDisconnectReason, NativeStatusError, NativeWriteReport } from './Native';
import { NetInfo } from './NetTypes';
import { WatchRegistrations, cancelledWriteError, cancelledWriteReport, napiCall, napiSync, napiWatch } from './NapiCalls';
import { bleMtu, bleProfile, packet, writeReport } from './NapiModels';
import { napiFlow, responseOption } from './NapiOptions';
import { BleMtu, BleProfileInfo, CustomFlowConfig, WriteOptions } from './Options';
import { EventSink, Stop } from './Stream';
import { ErrorCode, WriteModeCode } from './Wire';

export class NapiChannel implements NativeBleChannel {
  private readonly native: NativeModule;
  private readonly handle: NativeHandle;
  private lastSnapshot: ChannelSnapshot;
  private closed: boolean = false;
  private readonly packetRegistrations: WatchRegistrations = new WatchRegistrations();
  private readonly stateListeners: Set<(state: number) => void> = new Set<(state: number) => void>();

  constructor(native: NativeModule, result: OpenResult) {
    this.native = native;
    this.handle = result.handle;
    this.lastSnapshot = result;
  }

  private snapshot(): ChannelSnapshot {
    if (!this.closed) {
      try {
        this.lastSnapshot = napiSync(() => this.native.channelSnapshot(this.handle));
      } catch (error) {
        if (!(error instanceof NativeStatusError) || error.status !== ErrorCode.DISCONNECTED) throw error;
      }
    }
    return this.lastSnapshot;
  }

  state(): number { return this.snapshot().state; }
  maxPacketSize(): number { return this.snapshot().maxPacketSize; }
  disconnectReason(): NativeDisconnectReason | undefined {
    const raw = this.snapshot();
    if (raw.disconnectKind === undefined || raw.disconnectKind === 0) return undefined;
    return { kind: raw.disconnectKind, status: raw.status, message: raw.message };
  }
  async netInfo(): Promise<NetInfo> {
    const info = await napiCall(() => this.native.invoke('netInfo', { handle: this.handle }));
    return { localIp: info.localIp, remoteIp: info.remoteIp, localPort: info.localPort, remotePort: info.remotePort,
      localScopeId: info.localScopeId, remoteScopeId: info.remoteScopeId };
  }
  async write(data: Uint8Array, mode: WriteModeCode, options?: WriteOptions): Promise<void> {
    if (options?.characteristicUuid !== undefined || options?.withResponse !== undefined) {
      const report = await this.writeReport(data, mode, options.characteristicUuid, options.withResponse);
      if (report.error !== undefined) throw report.error;
    } else {
      if (this.packetRegistrations.writeWasCancelled(await this.packetRegistrations.beforeWrite())) throw cancelledWriteError();
      await napiCall(() => this.native.invoke('write', { handle: this.handle, data: data, writeMode: mode }));
    }
  }
  async writeReport(data: Uint8Array, mode: WriteModeCode, characteristicUuid?: string,
    withResponse?: boolean, onSubmitted?: () => void): Promise<NativeWriteReport> {
    const args: NativeArguments = { handle: this.handle, data: data, writeMode: mode,
      characteristicUuid: characteristicUuid, withResponse: responseOption(withResponse), onSubmitted: onSubmitted };
    const targeted = characteristicUuid !== undefined || withResponse !== undefined;
    if (this.packetRegistrations.writeWasCancelled(await this.packetRegistrations.beforeWrite())) return cancelledWriteReport(data.length);
    const raw = await napiCall(() => this.native.invoke(targeted ? 'bleWrite' : 'writeReport', args));
    return writeReport(raw);
  }
  cancelWrites(): void {
    this.packetRegistrations.cancelPendingWrites();
    napiSync(() => this.native.cancelWrites(this.handle));
  }

  read(length: number, timeoutMs: number, exact: boolean, signal?: AbortSignal): Promise<Uint8Array> {
    if (signal === undefined || length === 0) {
      return napiCall(() => this.native.invoke(exact ? 'readExact' : 'read', {
        handle: this.handle, length: length, timeoutMs: timeoutMs,
      }));
    }
    return this.readCancellable(length, timeoutMs, exact, signal);
  }
  private async readCancellable(length: number, timeoutMs: number, exact: boolean, signal: AbortSignal): Promise<Uint8Array> {
    const deadline = Date.now() + timeoutMs;
    const chunks: Uint8Array[] = [];
    let received = 0;
    do {
      throwIfAborted(signal);
      const slice = Math.min(20, Math.max(0, deadline - Date.now()));
      let chunk: Uint8Array;
      try {
        chunk = await napiCall(() => this.native.invoke('read', { handle: this.handle, length: length - received,
          timeoutMs: slice }));
      } catch (error) {
        throwIfAborted(signal);
        if (error instanceof NativeStatusError && error.status === ErrorCode.TIMEOUT && Date.now() < deadline) continue;
        throw error;
      }
      throwIfAborted(signal);
      if (!exact || chunk.length === length) return chunk;
      chunks.push(chunk);
      received += chunk.length;
      if (received < length && Date.now() >= deadline) throw new NativeStatusError(ErrorCode.TIMEOUT, 'Read timed out');
    } while (received < length);
    const data = new Uint8Array(length);
    let offset = 0;
    for (const chunk of chunks) {
      data.set(chunk, offset);
      offset += chunk.length;
    }
    return data;
  }
  tryRead(length: number): Promise<Uint8Array> {
    return napiCall(() => this.native.invoke('tryRead', { handle: this.handle, length: length }));
  }
  clearReadBuffer(): Promise<void> { return napiCall(() => this.native.invoke('clearReadBuffer', { handle: this.handle })); }
  private watchData<T>(sink: EventSink<T>, capacity: number, convert: (raw: NativePacket) => T | undefined): Stop {
    return this.packetRegistrations.add<T, NativePacket>(this.native, sink, (event: (value: NativeEvent<NativePacket>) => void) =>
      this.native.subscribe('watch', { handle: this.handle, queueCapacity: capacity }, event), convert);
  }
  watch(sink: EventSink<Uint8Array>, capacity: number): Stop {
    return this.watchData<Uint8Array>(sink, capacity, (raw: NativePacket): Uint8Array | undefined =>
      raw.kind === 1 ? undefined : raw.data);
  }
  watchPackets(sink: EventSink<Packet>, capacity: number): Stop {
    return this.watchData<Packet>(sink, capacity, packet);
  }
  watchState(sink: EventSink<number>): Stop {
    let last = this.state();
    sink.push(last);
    if (sink.done) return () => Promise.resolve();
    const update = (state: number): void => {
      if (state === last || sink.done) return;
      last = state;
      sink.push(state);
    };
    this.stateListeners.add(update);
    const stop = napiWatch<number, number>(this.native, sink,
      async (callback: (event: NativeEvent<number>) => void): Promise<NativeHandle> => {
        const token = await this.native.subscribe('watchState', { handle: this.handle }, callback);
        // Reconcile any transition that happened before registration completed.
        try {
          if (!sink.done) update(this.state());
        } catch (error) {
          sink.fail(error as Error);
        }
        return token;
      }, (value: number): undefined => {
        update(value);
        return undefined;
      });
    return (): Promise<void> => {
      this.stateListeners.delete(update);
      return stop();
    };
  }
  setCustomFlow(config: CustomFlowConfig | null, signal?: AbortSignal): Promise<void> {
    return abortable(signal, () => napiCall(() => this.native.invoke('setCustomFlow', { handle: this.handle,
      flow: config === null ? null : napiFlow(config) })));
  }

  readCharacteristic(uuid: string, serviceUuid: string | undefined, timeoutMs: number, signal?: AbortSignal): Promise<Uint8Array> {
    return abortable(signal, () => napiCall(() => this.native.invoke('bleRead', { handle: this.handle,
      characteristicUuid: uuid, serviceUuid: serviceUuid, timeoutMs: timeoutMs })));
  }
  async mtu(): Promise<BleMtu> { return bleMtu(await napiCall(() => this.native.invoke('bleMtu', { handle: this.handle }))); }
  async profileInfo(): Promise<BleProfileInfo> {
    return bleProfile(await napiCall(() => this.native.invoke('bleProfile', { handle: this.handle })));
  }
  watchMtu(sink: EventSink<BleMtu>): Stop {
    return napiWatch(this.native, sink, callback => this.native.subscribe('watchBleMtu', { handle: this.handle }, callback), bleMtu);
  }

  async close(): Promise<void> {
    this.lastSnapshot = await napiCall(() => this.native.invoke('close', { handle: this.handle }));
    this.closed = true;
    // The close promise can settle before the native state event is delivered.
    this.stateListeners.forEach((update: (state: number) => void): void => update(this.lastSnapshot.state));
  }
}
