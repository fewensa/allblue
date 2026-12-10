import { AccessRequest } from './AccessTypes';
import { Packet } from './ChannelTypes';
import { AbortSignal } from './Cancellation';
import { DeviceRecord } from './Device';
import { InternalError, errorFromStatus, hidErrorFromStatus } from './Errors';
import { HidFilter, HidInputReport } from './HidTypes';
import { NetInfo, NetInterface, ProcessNetworkTarget, WifiAccessPoint, WifiHotspotConfig,
  WifiHotspotInfo, WifiHotspotState } from './NetTypes';
import { BleMtu, BleProfileInfo, CustomFlowConfig, DeviceOptions, Endpoint, OpenRetry, WriteOptions } from './Options';
import { CallbackSink, EventSink, EventStream, Start, Stop } from './Stream';
import { BleAdapterState, TransportCode, WriteModeCode } from './Wire';

/** The adapter converts N-API rejections into this shape before exposing them to SDK code. */
export class NativeStatusError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}
export interface NativeWriteReport {
  readonly outcome: number;
  readonly confirmation: number;
  readonly confirmedBytes: number;
  readonly submittedUnknownBytes: number | null;
  readonly unsubmittedBytes: number;
  readonly observesSubmission: boolean;
  readonly error?: NativeStatusError;
}
export interface NativeDisconnectReason {
  readonly kind: number;
  readonly status?: number;
  readonly message?: string;
}
export interface NativeAccessResult {
  readonly status: number;
  readonly endpoint?: Endpoint;
  readonly message?: string;
}
export interface NativeHidInfo {
  readonly id: string;
  readonly path: string;
  readonly vid: number;
  readonly pid: number;
  readonly releaseNumber: number;
  readonly usagePage: number;
  readonly usage: number;
  readonly busType: number;
  readonly serialNumber: string | null;
  readonly manufacturer: string | null;
  readonly product: string | null;
  readonly maxInputReportLen: number;
  readonly maxOutputReportLen: number;
  readonly maxFeatureReportLen: number;
}
export interface NativeLease { close(): Promise<void> }
export interface NativeHotspotSession extends NativeLease {
  readonly info: WifiHotspotInfo;
  watchState(sink: EventSink<WifiHotspotState>): Stop;
}
export interface NativeAccessoryEvent {
  readonly attached: boolean;
  readonly device: DeviceRecord;
}
export interface NativeOpenOptions {
  readonly interactive: boolean;
  readonly retry?: OpenRetry;
  readonly signal?: AbortSignal;
}

export interface NativeChannel extends NativeLease {
  state(): number;
  disconnectReason(): NativeDisconnectReason | undefined;
  maxPacketSize(): number;
  netInfo(): Promise<NetInfo>;
  write(data: Uint8Array, mode: WriteModeCode, options?: WriteOptions): Promise<void>;
  writeReport(data: Uint8Array, mode: WriteModeCode, characteristicUuid?: string, withResponse?: boolean,
    onSubmitted?: () => void): Promise<NativeWriteReport>;
  cancelWrites(): void;
  read(maxBytes: number, timeoutMs: number, exact: boolean, signal?: AbortSignal): Promise<Uint8Array>;
  tryRead(maxBytes: number): Promise<Uint8Array>;
  clearReadBuffer(): Promise<void>;
  watch(sink: EventSink<Uint8Array>, capacity: number): Stop;
  watchPackets(sink: EventSink<Packet>, capacity: number): Stop;
  watchState(sink: EventSink<number>): Stop;
  setCustomFlow(config: CustomFlowConfig | null, signal?: AbortSignal): Promise<void>;
}
export interface NativeBleChannel extends NativeChannel {
  readCharacteristic(uuid: string, serviceUuid: string | undefined, timeoutMs: number,
    signal?: AbortSignal): Promise<Uint8Array>;
  profileInfo(): Promise<BleProfileInfo>;
  mtu(): Promise<BleMtu>;
  watchMtu(sink: EventSink<BleMtu>): Stop;
}
export interface NativeHidDevice extends NativeLease {
  writeOutputReport(reportId: number, payload: Uint8Array): Promise<number>;
  writeReport(reportId: number, payload: Uint8Array, onSubmitted?: () => void): Promise<NativeWriteReport>;
  cancelWrites(): void;
  readInputReport(maxBytes: number, timeoutMs: number): Promise<HidInputReport>;
  clearReadBuffer(): Promise<void>;
  sendFeatureReport(reportId: number, payload: Uint8Array): Promise<void>;
  getFeatureReport(reportId: number, maxLength: number): Promise<Uint8Array>;
  watchInputReports(sink: EventSink<HidInputReport>, capacity: number): Stop;
}

export interface NativeApi {
  supportedTransports(): number;
  devices(transport: TransportCode): Promise<DeviceRecord[]>;
  discover(transport: TransportCode, options: DeviceOptions, sink: EventSink<DeviceRecord>): Stop;
  isDiscovering(transport: TransportCode): Promise<boolean>;
  watchDiscoveryState(transport: TransportCode, sink: EventSink<boolean>): Stop;
  open(endpoint: Endpoint, options: NativeOpenOptions): Promise<NativeChannel>;
  openBle(endpoint: Endpoint, options: NativeOpenOptions): Promise<NativeBleChannel>;
  openCustomLoopback(): Promise<NativeChannel>;
  access(request: AccessRequest, interactive: boolean, signal?: AbortSignal): Promise<NativeAccessResult>;
  bleAdapterState(): Promise<BleAdapterState>;
  watchBleAdapterState(sink: EventSink<BleAdapterState>): Stop;
  showAccessoryPicker(timeoutMs?: number): Promise<void>;
  watchAccessories(sink: EventSink<NativeAccessoryEvent>): Stop;
  netInterfaces(): Promise<NetInterface[]>;
  acquireProcessNetwork(target: ProcessNetworkTarget): Promise<NativeLease>;
  scanWifi(timeoutMs: number, signal?: AbortSignal): Promise<WifiAccessPoint[]>;
  currentNetwork(): Promise<WifiAccessPoint | undefined>;
  connectWifi(config: WifiHotspotConfig): Promise<NativeHotspotSession>;
  cancelWifiConnect(): void;
  hidDevices(): Promise<NativeHidInfo[]>;
  hidDiscover(interactive: boolean, capacity: number, sink: EventSink<NativeHidInfo>): Stop;
  hidIsDiscovering(): Promise<boolean>;
  hidWatchDiscoveryState(sink: EventSink<boolean>): Stop;
  hidOpen(path: string, options: NativeOpenOptions, filters?: readonly HidFilter[]): Promise<NativeHidDevice>;
  hidOpenCustomLoopback(): Promise<NativeHidDevice>;
}

let api: NativeApi | undefined;
export function bindNative(binding: NativeApi): void { api = binding; }
export function native(): NativeApi {
  const binding = api;
  if (binding === undefined) throw new InternalError('OHOS native bridge has not been loaded');
  return binding;
}

export function translate(error: Error, hid: boolean = false): Error {
  if (error instanceof NativeStatusError) {
    return hid ? hidErrorFromStatus(error.status, error.message) : errorFromStatus(error.status, error.message);
  }
  return error;
}

export async function nativeCall<T>(operation: () => Promise<T>, hid: boolean = false): Promise<T> {
  try {
    return await operation();
  } catch (error) {
    throw translate(error instanceof Error ? error : new InternalError(String(error)), hid);
  }
}

export function nativeSync<T>(operation: () => T, hid: boolean = false): T {
  try {
    return operation();
  } catch (error) {
    throw translate(error instanceof Error ? error : new InternalError(String(error)), hid);
  }
}

export function nativeStream<T>(start: Start<T>, signal?: AbortSignal, capacity?: number,
  hid: boolean = false): EventStream<T> {
  return new EventStream<T>((sink: EventSink<T>): Stop => {
    const mapped = new CallbackSink<T>((value: T): void => sink.push(value), () => sink.finish(),
      (error: Error): void => sink.fail(translate(error, hid)), () => sink.done);
    const stop = nativeSync(() => start(mapped), hid);
    return (): Promise<void> => nativeCall(stop, hid);
  }, signal, capacity);
}

export function mapEvents<T, R>(sink: EventSink<T>, convert: (value: R) => T | undefined): EventSink<R> {
  return new CallbackSink<R>((value: R): void => {
      if (sink.done) return;
      try {
        const mapped = convert(value);
        if (mapped !== undefined) sink.push(mapped);
      } catch (error) {
        sink.fail(error instanceof Error ? error : new InternalError(String(error)));
      }
    }, () => sink.finish(), (error: Error): void => sink.fail(error), () => sink.done);
}
