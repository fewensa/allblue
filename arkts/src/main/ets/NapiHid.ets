import type { NativeHandle, NativeHidReport, NativeModule } from 'liballblue_ohos_napi.so';
import { HidInputReport } from './HidTypes';
import { NativeHidDevice, NativeWriteReport } from './Native';
import { WatchRegistrations, cancelledWriteError, cancelledWriteReport, napiCall, napiSync } from './NapiCalls';
import { writeReport } from './NapiModels';
import { EventSink, Stop } from './Stream';

export class NapiHid implements NativeHidDevice {
  private readonly native: NativeModule;
  private readonly handle: NativeHandle;
  private readonly registrations: WatchRegistrations = new WatchRegistrations();
  constructor(native: NativeModule, handle: NativeHandle) {
    this.native = native;
    this.handle = handle;
  }

  async writeOutputReport(reportId: number, payload: Uint8Array): Promise<number> {
    if (this.registrations.writeWasCancelled(await this.registrations.beforeWrite())) throw cancelledWriteError();
    return napiCall(() => this.native.invoke('hidWrite', { handle: this.handle, reportId: reportId, data: payload }));
  }
  async writeReport(reportId: number, payload: Uint8Array, submit?: () => void): Promise<NativeWriteReport> {
    if (this.registrations.writeWasCancelled(await this.registrations.beforeWrite())) return cancelledWriteReport(payload.length);
    return writeReport(await napiCall(() => this.native.invoke('hidWriteReport', { handle: this.handle,
      reportId: reportId, data: payload, onSubmitted: submit })));
  }
  cancelWrites(): void {
    this.registrations.cancelPendingWrites();
    napiSync(() => this.native.cancelWrites(this.handle));
  }
  async readInputReport(maxBytes: number, timeoutMs: number): Promise<HidInputReport> {
    return hidReport(await napiCall(() => this.native.invoke('hidRead', { handle: this.handle,
      length: maxBytes, timeoutMs: timeoutMs })));
  }
  clearReadBuffer(): Promise<void> {
    return napiCall(() => this.native.invoke('hidClearReadBuffer', { handle: this.handle }));
  }
  sendFeatureReport(reportId: number, payload: Uint8Array): Promise<void> {
    return napiCall(() => this.native.invoke('hidSendFeature', { handle: this.handle, reportId: reportId, data: payload }));
  }
  getFeatureReport(reportId: number, maxLength: number): Promise<Uint8Array> {
    return napiCall(() => this.native.invoke('hidGetFeature', { handle: this.handle, reportId: reportId, length: maxLength }));
  }
  watchInputReports(sink: EventSink<HidInputReport>, capacity: number): Stop {
    return this.registrations.add<HidInputReport, NativeHidReport>(this.native, sink, callback =>
      this.native.subscribe('hidWatchInputReports', { handle: this.handle, queueCapacity: capacity }, callback), hidReport);
  }
  close(): Promise<void> { return napiCall(() => this.native.invoke('hidClose', { handle: this.handle })); }
}

function hidReport(report: NativeHidReport): HidInputReport { return { reportId: report.reportId, data: report.data }; }
