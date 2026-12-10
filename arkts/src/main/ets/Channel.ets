import { abortable, throwIfAborted } from './Cancellation';
import { DisconnectReason, Packet, WriteReport } from './ChannelTypes';
import { InternalError, InvalidArgumentError } from './Errors';
import { NativeBleChannel, NativeChannel, NativeWriteReport, nativeCall, nativeSync, translate } from './Native';
import { NetInfo } from './NetTypes';
import { BleMtu, BleProfileInfo, CustomFlowConfig, GattReadOptions, ReadOptions, SignalOptions,
  WatchOptions, WriteOptions, WriteReportOptions } from './Options';
import { OwnedStreams } from './OwnedStreams';
import { CallbackSink, ChannelWritable, EventSink, EventStream, Stop } from './Stream';
import { ConnectionState, WriteMode, connectionStateFromCode, disconnectKindFromCode, writeConfirmationFromCode,
  writeModeCode, writeOutcomeFromCode } from './Wire';

export function reportFromNative(raw: NativeWriteReport, hid: boolean = false): WriteReport {
  return {
    outcome: writeOutcomeFromCode(raw.outcome),
    confirmation: writeConfirmationFromCode(hid && raw.confirmation !== 1 ? 0 : raw.confirmation),
    confirmedBytes: raw.confirmedBytes,
    submittedUnknownBytes: raw.submittedUnknownBytes,
    unsubmittedBytes: raw.unsubmittedBytes,
    observesSubmission: raw.observesSubmission,
    error: raw.error === undefined ? undefined : translate(raw.error, hid),
  };
}

export class Submission {
  private failure?: Error;
  private notified: boolean = false;
  private readonly callback?: () => void;

  constructor(callback?: () => void) { this.callback = callback; }

  notify(): void {
    if (this.notified) return;
    this.notified = true;
    try {
      this.callback?.();
    } catch (error) {
      this.failure = error instanceof Error ? error : new InternalError(String(error));
    }
  }

  check(): void {
    const failure = this.failure;
    if (failure !== undefined) throw failure;
  }
}

export function checkedLength(value: number, field: string): number {
  if (!Number.isSafeInteger(value) || value < 0) throw new InvalidArgumentError(field + ' must be a non-negative integer');
  return value;
}

export class ALLBlueChannel {
  readonly writable: ChannelWritable;
  protected readonly streams: OwnedStreams = new OwnedStreams();
  private readonly channel: NativeChannel;

  constructor(channel: NativeChannel) {
    this.channel = channel;
    this.writable = new ChannelWritable((data: Uint8Array): Promise<void> => this.write(data), () => this.close());
  }

  get state(): ConnectionState { return connectionStateFromCode(nativeSync(() => this.channel.state())); }
  get disconnectReason(): DisconnectReason | undefined {
    const raw = nativeSync(() => this.channel.disconnectReason());
    if (raw === undefined) return undefined;
    const kind = disconnectKindFromCode(raw.kind);
    return kind === undefined ? undefined : { kind: kind, status: raw.status, message: raw.message };
  }
  get maxPacketSize(): number { return nativeSync(() => this.channel.maxPacketSize()); }
  netInfo(): Promise<NetInfo> { return nativeCall(() => this.channel.netInfo()); }

  write(data: Uint8Array, options?: WriteOptions): Promise<void> {
    return abortable(options?.signal,
      () => nativeCall(() => this.channel.write(data, writeModeCode(options?.mode ?? WriteMode.Default), options)),
      (): void => { this.close().catch((): void => {}); });
  }

  async writeReport(data: Uint8Array, options?: WriteReportOptions): Promise<WriteReport> {
    const submit = new Submission(options?.onSubmitted);
    const callback = options?.onSubmitted === undefined ? undefined : (): void => submit.notify();
    const raw = await nativeCall(() => this.channel.writeReport(data, writeModeCode(options?.mode ?? WriteMode.Default),
      options?.characteristicUuid, options?.withResponse, callback));
    submit.check();
    return reportFromNative(raw);
  }

  cancelWrites(): void { nativeSync(() => this.channel.cancelWrites()); }

  private readBytes(length: number, exact: boolean, options?: ReadOptions): Promise<Uint8Array> {
    return nativeCall(() => {
      const signal = options?.signal;
      throwIfAborted(signal);
      return this.channel.read(checkedLength(length, 'length'), checkedLength(options?.timeoutMs ?? 30000, 'timeoutMs'),
        exact, signal);
    });
  }

  read(maxBytes: number = 65536, options?: ReadOptions): Promise<Uint8Array> {
    return this.readBytes(maxBytes, false, options);
  }
  readExact(length: number, options?: ReadOptions): Promise<Uint8Array> { return this.readBytes(length, true, options); }
  tryRead(maxBytes: number = 65536): Promise<Uint8Array> {
    return nativeCall(() => this.channel.tryRead(checkedLength(maxBytes, 'maxBytes')));
  }
  clearReadBuffer(): Promise<void> { return nativeCall(() => this.channel.clearReadBuffer()); }

  watch(options?: WatchOptions): EventStream<Uint8Array> {
    const capacity = options?.queueCapacity ?? 256;
    return this.streams.watch<Uint8Array>((sink: EventSink<Uint8Array>): Stop => this.channel.watch(sink, capacity),
      options?.signal, capacity);
  }
  watchPackets(options?: WatchOptions): EventStream<Packet> {
    const capacity = options?.queueCapacity ?? 256;
    return this.streams.watch<Packet>((sink: EventSink<Packet>): Stop => this.channel.watchPackets(sink, capacity),
      options?.signal, capacity);
  }
  watchState(options?: SignalOptions): EventStream<ConnectionState> {
    return this.streams.watch<ConnectionState>((sink: EventSink<ConnectionState>): Stop => {
      const listener = new CallbackSink<number>((code: number): void => {
        const state = connectionStateFromCode(code);
        sink.push(state);
        if (state === ConnectionState.Disconnected) sink.finish();
      }, () => sink.finish(), (error: Error): void => sink.fail(error), () => sink.done);
      return this.channel.watchState(listener);
    }, options?.signal);
  }

  setCustomFlow(config: CustomFlowConfig | null, options?: SignalOptions): Promise<void> {
    return abortable(options?.signal, () => nativeCall(() => this.channel.setCustomFlow(config, options?.signal)));
  }

  close(): Promise<void> { return this.streams.close(() => nativeCall(() => this.channel.close())); }
}

export class BleChannel extends ALLBlueChannel {
  private readonly bleChannel: NativeBleChannel;
  constructor(channel: NativeBleChannel) {
    super(channel);
    this.bleChannel = channel;
  }
  writeCharacteristic(data: Uint8Array, options?: WriteOptions): Promise<void> {
    return this.write(data, options);
  }
  writeCharacteristicReport(data: Uint8Array, options?: WriteReportOptions): Promise<WriteReport> {
    return this.writeReport(data, options);
  }
  readCharacteristic(characteristicUuid: string, options?: GattReadOptions): Promise<Uint8Array> {
    return nativeCall(() => {
      throwIfAborted(options?.signal);
      return this.bleChannel.readCharacteristic(characteristicUuid, options?.serviceUuid,
        checkedLength(options?.timeoutMs ?? 30000, 'timeoutMs'), options?.signal);
    });
  }
  profileInfo(): Promise<BleProfileInfo> { return nativeCall(() => this.bleChannel.profileInfo()); }
  mtu(): Promise<BleMtu> { return nativeCall(() => this.bleChannel.mtu()); }
  watchMtu(options?: SignalOptions): EventStream<BleMtu> {
    return this.streams.watch<BleMtu>((sink: EventSink<BleMtu>): Stop => this.bleChannel.watchMtu(sink), options?.signal);
  }
}

export function isBleChannel(channel: ALLBlueChannel): boolean { return channel instanceof BleChannel; }
