import { abortable } from './Cancellation';
import { reportFromNative, Submission } from './Channel';
import { deviceText } from './Device';
import { HidInvalidArgumentError } from './Errors';
import { ALLBlueHidInfo, HidDeviceFilter, HidDiscoverOptions, HidInputReport, HidOpenOptions, HidReadOptions,
  HidSignalOptions, HidWatchOptions, HidWriteReport, HidWriteReportOptions, hidLength, validateReportId } from './HidTypes';
import { NativeHidDevice, NativeHidInfo, mapEvents, native, nativeCall, nativeStream, nativeSync } from './Native';
import { controlledOpen } from './Open';
import { OwnedStreams } from './OwnedStreams';
import { EventSink, EventStream, Stop } from './Stream';
import { hidBusFromCode } from './Wire';

function hidInfo(raw: NativeHidInfo): ALLBlueHidInfo {
  return {
    id: deviceText(raw.id) ?? '',
    path: deviceText(raw.path) ?? '',
    vid: raw.vid,
    pid: raw.pid,
    releaseNumber: raw.releaseNumber,
    usagePage: raw.usagePage,
    usage: raw.usage,
    busType: hidBusFromCode(raw.busType),
    serialNumber: deviceText(raw.serialNumber) ?? null,
    manufacturer: deviceText(raw.manufacturer) ?? null,
    product: deviceText(raw.product) ?? null,
    maxInputReportLen: raw.maxInputReportLen,
    maxOutputReportLen: raw.maxOutputReportLen,
    maxFeatureReportLen: raw.maxFeatureReportLen,
  };
}

function discoverOptions(options?: HidDeviceFilter | HidDiscoverOptions): HidDiscoverOptions {
  if (typeof options === 'function') return { filter: options };
  return options ?? {};
}

export class ALLBlueHidDevice {
  private readonly handle: NativeHidDevice;
  private readonly streams: OwnedStreams = new OwnedStreams(true);
  private constructor(handle: NativeHidDevice) { this.handle = handle; }

  static devices(filterOrOptions?: HidDeviceFilter | HidDiscoverOptions): Promise<ALLBlueHidInfo[]> {
    const options = discoverOptions(filterOrOptions);
    return abortable(options.signal, async (): Promise<ALLBlueHidInfo[]> => {
      const list = await nativeCall(() => native().hidDevices(), true);
      return list.map(hidInfo).filter((info: ALLBlueHidInfo): boolean => options.filter?.(info) ?? true);
    });
  }
  static discover(filterOrOptions?: HidDeviceFilter | HidDiscoverOptions): EventStream<ALLBlueHidInfo> {
    const options = discoverOptions(filterOrOptions);
    const capacity = options.queueCapacity ?? 256;
    return nativeStream<ALLBlueHidInfo>((sink: EventSink<ALLBlueHidInfo>): Stop =>
      native().hidDiscover(options.interactive ?? false, capacity, mapEvents<ALLBlueHidInfo, NativeHidInfo>(sink,
        (raw: NativeHidInfo): ALLBlueHidInfo | undefined => {
          const info = hidInfo(raw);
          return (options.filter?.(info) ?? true) ? info : undefined;
        })), options.signal, capacity, true);
  }
  static isDiscovering(): Promise<boolean> { return nativeCall(() => native().hidIsDiscovering(), true); }
  static watchDiscoveryState(options?: HidSignalOptions): EventStream<boolean> {
    return nativeStream<boolean>((sink: EventSink<boolean>): Stop => native().hidWatchDiscoveryState(sink),
      options?.signal, undefined, true);
  }

  static async open(target: ALLBlueHidInfo | string, options?: HidOpenOptions): Promise<ALLBlueHidDevice> {
    const path = typeof target === 'string' ? target : target.path || target.id;
    if (path.length === 0 || path.includes('\0')) {
      throw new HidInvalidArgumentError('HID target must specify a non-empty id or path');
    }
    const handle = await controlledOpen(options, job => native().hidOpen(path, job, options?.filters), true);
    return new ALLBlueHidDevice(handle);
  }
  static async openCustomLoopback(options?: HidSignalOptions): Promise<ALLBlueHidDevice> {
    const handle = await abortable(options?.signal, () => nativeCall(() => native().hidOpenCustomLoopback(), true),
      undefined, (late: NativeHidDevice): Promise<void> => nativeCall(() => late.close(), true));
    return new ALLBlueHidDevice(handle);
  }

  writeOutputReport(reportId: number, payload: Uint8Array, options?: HidSignalOptions): Promise<number> {
    return abortable(options?.signal, () =>
      nativeCall(() => this.handle.writeOutputReport(validateReportId(reportId), payload), true),
      (): void => { this.close().catch((): void => {}); });
  }
  async writeReport(reportId: number, payload: Uint8Array, options?: HidWriteReportOptions): Promise<HidWriteReport> {
    const submit = new Submission(options?.onSubmitted);
    const callback = options?.onSubmitted === undefined ? undefined : (): void => submit.notify();
    const raw = await nativeCall(() => this.handle.writeReport(validateReportId(reportId), payload, callback), true);
    submit.check();
    const report = reportFromNative(raw, true);
    return {
      reportId: reportId, outcome: report.outcome, confirmation: report.confirmation,
      confirmedBytes: report.confirmedBytes, submittedUnknownBytes: report.submittedUnknownBytes,
      unsubmittedBytes: report.unsubmittedBytes, observesSubmission: report.observesSubmission, error: report.error,
    };
  }
  cancelWrites(): void { nativeSync(() => this.handle.cancelWrites(), true); }

  readInputReport(maxBytes: number = 64, options?: HidReadOptions): Promise<HidInputReport> {
    return abortable(options?.signal, () => nativeCall(() => this.handle.readInputReport(hidLength(maxBytes, 'maxBytes'),
      hidLength(options?.timeoutMs ?? 5000, 'timeoutMs')), true),
      (): void => { this.close().catch((): void => {}); });
  }
  clearReadBuffer(): Promise<void> { return nativeCall(() => this.handle.clearReadBuffer(), true); }
  sendFeatureReport(reportId: number, payload: Uint8Array, options?: HidSignalOptions): Promise<void> {
    return abortable(options?.signal, () =>
      nativeCall(() => this.handle.sendFeatureReport(validateReportId(reportId), payload), true));
  }
  getFeatureReport(reportId: number, maxLength: number = 64, options?: HidSignalOptions): Promise<Uint8Array> {
    return abortable(options?.signal, () =>
      nativeCall(() => this.handle.getFeatureReport(validateReportId(reportId), hidLength(maxLength, 'maxLength')), true));
  }
  watchInputReports(options?: HidWatchOptions): EventStream<HidInputReport> {
    const capacity = options?.queueCapacity ?? 256;
    return this.streams.watch<HidInputReport>((sink: EventSink<HidInputReport>): Stop =>
      this.handle.watchInputReports(sink, capacity), options?.signal, capacity);
  }
  close(): Promise<void> { return this.streams.close(() => nativeCall(() => this.handle.close(), true)); }
}

export function openCustomHidLoopback(options?: HidSignalOptions): Promise<ALLBlueHidDevice> {
  return ALLBlueHidDevice.openCustomLoopback(options);
}
