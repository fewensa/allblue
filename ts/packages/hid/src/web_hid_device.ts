import { discoverWebHid, webHidDiscovery } from "./web-discovery.js";
import { openWebHid } from "./web-open.js";
import { throwIfAborted, abortError, abortable, SerialWrites, WriteProgress } from "@allbluex/core";
import {
  HidDisconnectedError,
  HidInvalidArgumentError,
  HidPacketTooBigError,
  HidTimeoutError,
  normalizeDiscoverOptions,
  normalizeFeatureReportPayload,
  validateReportId,
  type ALLBlueHidInfo,
  type HidDeviceFilter,
  type HidDiscoverOptions,
  type HidInputReport,
  type HidOpenOptions,
  type HidReadOptions,
  type HidSignalOptions,
  type HidWatchOptions,
  type HidWriteReport,
  type HidWriteReportOptions,
} from "./hid_types.js";
import {
  copyView,
  getOptionalWebHid,
  getWebHid,
  mapWebHidError,
  toArrayBuffer,
  toHidInfo,
  type WebHidConnectionEvent,
  type WebHidDeviceLike,
  type WebHidInputReportEvent,
} from "./web_hid_types.js";

const DEFAULT_QUEUE_CAPACITY = 256;

interface WatcherEntry {
  enqueue(report: HidInputReport): void;
  close(): void;
}

export class ALLBlueHidDevice implements AsyncDisposable {
  private readonly trackBQueue: HidInputReport[] = [];
  private readonly readWaiters = new Set<() => void>();
  private readonly watchers = new Set<WatcherEntry>();
  private readonly outputWrites = new SerialWrites();
  private readonly outputLifetime = new AbortController();
  private readonly onInputReport: (event: WebHidInputReportEvent) => void;
  private readonly onDisconnect: (event: WebHidConnectionEvent) => void;
  private closed = false;
  private closing: Promise<void> | undefined;

  private constructor(private readonly device: WebHidDeviceLike) {
    this.onInputReport = event => {
      if (this.closed) return;
      const report: HidInputReport = {
        reportId: event.reportId & 0xff,
        data: copyView(event.data),
      };
      if (this.trackBQueue.length >= DEFAULT_QUEUE_CAPACITY) {
        this.trackBQueue.shift();
      }
      this.trackBQueue.push(report);
      for (const watcher of this.watchers) {
        const clone = new Uint8Array(report.data.byteLength);
        clone.set(report.data);
        watcher.enqueue({ reportId: report.reportId, data: clone });
      }
      this.notifyReadWaiters();
    };

    this.onDisconnect = event => {
      if (event.device === this.device) {
        this.markDisconnected();
      }
    };

    this.device.addEventListener("inputreport", this.onInputReport);
    getOptionalWebHid()?.addEventListener?.("disconnect", this.onDisconnect);
  }

  static async devices(
    filterOrOptions?: HidDeviceFilter | HidDiscoverOptions,
  ): Promise<ALLBlueHidInfo[]> {
    const { filter, signal } = normalizeDiscoverOptions(filterOrOptions);
    throwIfAborted(signal);
    const hid = getWebHid();
    const raw = await abortable(signal, () => hid.getDevices());
    const list = raw.map(toHidInfo);
    return filter ? list.filter(filter) : list;
  }

  static discover(options?: HidDeviceFilter | HidDiscoverOptions) {
    return discoverWebHid(normalizeDiscoverOptions(options));
  }

  static isDiscovering() { return webHidDiscovery().active; }

  static watchDiscoveryState(options: HidSignalOptions = {}) {
    return webHidDiscovery().watch(options);
  }

  static open(target: ALLBlueHidInfo | string, options: HidOpenOptions = {}) {
    return openWebHid(target, options, device => new ALLBlueHidDevice(device));
  }

  private notifyReadWaiters(): void {
    const waiters = Array.from(this.readWaiters);
    this.readWaiters.clear();
    for (const wake of waiters) wake();
  }

  private markDisconnected(): void {
    if (this.closed) return;
    this.closed = true;
    const error = new HidDisconnectedError("HID device closed");
    this.outputWrites.cancel(error);
    this.outputLifetime.abort(error);
    this.device.removeEventListener("inputreport", this.onInputReport);
    getOptionalWebHid()?.removeEventListener?.("disconnect", this.onDisconnect);
    for (const watcher of this.watchers) {
      watcher.close();
    }
    this.watchers.clear();
    this.notifyReadWaiters();
  }

  async writeOutputReport(
    reportId: number,
    payload: Uint8Array,
    options?: HidSignalOptions,
  ): Promise<number> {
    throwIfAborted(options?.signal);
    validateReportId(reportId);
    if (!(payload instanceof Uint8Array)) {
      throw new HidInvalidArgumentError("payload must be a Uint8Array");
    }
    return abortable(options?.signal, () => this.sendOutput(reportId, payload, options?.signal));
  }

  async writeReport(reportId: number, payload: Uint8Array, options: HidWriteReportOptions = {}): Promise<HidWriteReport> {
    validateReportId(reportId);
    if (!(payload instanceof Uint8Array)) throw new HidInvalidArgumentError("payload must be a Uint8Array");
    const progress = new WriteProgress(payload.byteLength, "driverAccepted", false, options.onSubmitted);
    return this.sendOutput(reportId, payload, undefined, progress).then(
      () => ({ reportId, ...progress.result() }),
      error => ({ reportId, ...progress.failure(error) }),
    );
  }

  cancelWrites(): void { this.outputWrites.cancel(); }

  private sendOutput(reportId: number, data: Uint8Array, signal?: AbortSignal, progress?: WriteProgress): Promise<number> {
    const buffer = toArrayBuffer(data);
    return this.outputWrites.run(signal, async scope => {
      if (this.closed) throw new HidDisconnectedError("HID device closed");
      progress?.startPacket(buffer.byteLength);
      try {
        await abortable(this.outputLifetime.signal, () => this.device.sendReport(reportId, buffer));
      } catch (error) {
        if (this.closed) throw new HidDisconnectedError("HID device closed");
        throw mapWebHidError(error, "WebHID sendReport failed");
      }
      progress?.completePacket();
      throwIfAborted(scope);
      return buffer.byteLength;
    });
  }

  async readInputReport(maxBytes = 64, options?: HidReadOptions): Promise<HidInputReport> {
    if (!Number.isSafeInteger(maxBytes) || maxBytes < 0) {
      throw new HidInvalidArgumentError("maxBytes must be a non-negative integer");
    }
    const timeoutMs = options?.timeoutMs ?? 5000;
    const signal = options?.signal;
    const deadline = timeoutMs < 0 ? Number.POSITIVE_INFINITY : Date.now() + timeoutMs;

    for (;;) {
      throwIfAborted(signal);
      const next = this.trackBQueue[0];
      if (next) {
        if (next.data.byteLength > maxBytes) {
          throw new HidPacketTooBigError(
            `Input report (${next.data.byteLength} B) exceeds maxBytes (${maxBytes})`,
          );
        }
        this.trackBQueue.shift();
        return next;
      }
      if (this.closed) {
        throw new HidDisconnectedError("HID device closed");
      }
      if (timeoutMs === 0) {
        throw new HidTimeoutError("No HID input report immediately available");
      }
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw new HidTimeoutError(`readInputReport timed out after ${timeoutMs} ms`);
      }
      const outcome = await new Promise<"event" | "timeout">((resolve, reject) => {
        let timer: ReturnType<typeof setTimeout> | undefined;
        const cleanup = () => {
          this.readWaiters.delete(onEvent);
          if (timer !== undefined) clearTimeout(timer);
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
        this.readWaiters.add(onEvent);
        signal?.addEventListener("abort", onAbort, { once: true });
        if (Number.isFinite(remaining)) {
          timer = setTimeout(() => {
            cleanup();
            resolve("timeout");
          }, Math.max(0, remaining));
        }
      });
      if (outcome === "timeout" && this.trackBQueue.length === 0) {
        throw new HidTimeoutError(`readInputReport timed out after ${timeoutMs} ms`);
      }
    }
  }

  async clearReadBuffer(): Promise<void> {
    this.trackBQueue.length = 0;
  }

  async sendFeatureReport(
    reportId: number,
    payload: Uint8Array,
    options?: HidSignalOptions,
  ): Promise<void> {
    throwIfAborted(options?.signal);
    validateReportId(reportId);
    if (!(payload instanceof Uint8Array)) {
      throw new HidInvalidArgumentError("payload must be a Uint8Array");
    }
    if (this.closed) {
      throw new HidDisconnectedError("HID device closed");
    }
    try {
      await abortable(options?.signal, () => this.device.sendFeatureReport(reportId, toArrayBuffer(payload)));
    } catch (error) {
      throw mapWebHidError(error, "WebHID sendFeatureReport failed");
    }
  }

  async getFeatureReport(
    reportId: number,
    maxLength = 64,
    options?: HidSignalOptions,
  ): Promise<Uint8Array> {
    throwIfAborted(options?.signal);
    validateReportId(reportId);
    if (this.closed) {
      throw new HidDisconnectedError("HID device closed");
    }
    try {
      const view = await abortable(options?.signal, () => this.device.receiveFeatureReport(reportId));
      return normalizeFeatureReportPayload(reportId, copyView(view), maxLength);
    } catch (error) {
      throw mapWebHidError(error, "WebHID receiveFeatureReport failed");
    }
  }

  watchInputReports({ signal, queueCapacity }: HidWatchOptions = {}): ReadableStream<HidInputReport> {
    if (queueCapacity !== undefined && (!Number.isSafeInteger(queueCapacity) || queueCapacity < 1)) {
      throw new RangeError("queueCapacity must be positive");
    }
    if (this.closed) {
      throw new HidDisconnectedError("HID device closed");
    }
    const maxQueue = queueCapacity ?? DEFAULT_QUEUE_CAPACITY;
    let stopped = false;
    let entry: WatcherEntry | undefined;
    let onAbort: (() => void) | undefined;

    const cleanup = () => {
      if (stopped) return;
      stopped = true;
      if (entry) this.watchers.delete(entry);
      if (onAbort) signal?.removeEventListener("abort", onAbort);
    };

    return new ReadableStream<HidInputReport>(
      {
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
          entry = {
            enqueue(report) {
              if (stopped) return;
              if ((controller.desiredSize ?? 1) <= 0) return;
              try {
                controller.enqueue(report);
              } catch {
                cleanup();
              }
            },
            close() {
              if (stopped) return;
              cleanup();
              try {
                controller.close();
              } catch {
                // Stream already closed.
              }
            },
          };
          this.watchers.add(entry);
        },
        cancel() {
          cleanup();
        },
      },
      { highWaterMark: maxQueue },
    );
  }

  close(): Promise<void> {
    return (this.closing ??= (async () => {
      this.markDisconnected();
      await this.device.close().catch(() => {});
    })());
  }

  [Symbol.asyncDispose](): Promise<void> {
    return this.close();
  }
}
